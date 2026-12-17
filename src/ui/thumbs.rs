use crate::{
    detect::{Cancel, Project, Thumbnail},
    epic::Epic,
};
use base64::{Engine, prelude::BASE64_STANDARD};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::{ImageReader, Limits, imageops::FilterType};
use std::{
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

const SIZE: (u32, u32) = (480, 262);
const KEPT: usize = 64;

struct Slot {
    texture: Option<TextureHandle>,
    fresh: bool,
    used: u64,
}

enum Source {
    Known(Thumbnail),
    Web(Arc<Epic>, String),
}

type Request = (u64, Source);
type Answer = (u64, Option<ColorImage>);

struct Web {
    requests: Sender<Request>,
    stop: Cancel,
}

pub struct Thumbs {
    slots: HashMap<u64, Slot>,
    requests: Sender<Request>,
    sender: Sender<Answer>,
    answers: Receiver<Answer>,
    web: Option<Web>,
}

fn workers(count: usize, sender: &Sender<Answer>, ctx: &Context, stop: &Cancel) -> Sender<Request> {
    let (requests, queue) = channel::<Request>();
    let queue = Arc::new(Mutex::new(queue));
    for _ in 0..count {
        let (queue, sender) = (queue.clone(), sender.clone());
        let (ctx, stop) = (ctx.clone(), stop.clone());
        thread::spawn(move || {
            loop {
                let next = queue.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok((key, source)) = next else { break };
                if stop.is_cancelled() || sender.send((key, open(&source))).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }
    requests
}

fn open(source: &Source) -> Option<ColorImage> {
    match source {
        Source::Known(thumbnail) => load(thumbnail),
        Source::Web(epic, url) => {
            let path = epic.picture(url).ok()?;
            let image = load(&Thumbnail::File(path.clone()));
            if image.is_none() {
                let _ = fs::remove_file(path);
            }
            image
        }
    }
}

pub fn key(thumbnail: &Thumbnail) -> u64 {
    let mut hasher = DefaultHasher::new();
    match thumbnail {
        Thumbnail::File(path) => path.hash(&mut hasher),
        Thumbnail::Data(data) => {
            data.len().hash(&mut hasher);
            data.as_bytes()[data.len().saturating_sub(4096)..].hash(&mut hasher);
        }
    }
    hasher.finish()
}

impl Thumbs {
    pub fn new(ctx: &Context) -> Self {
        let (sender, answers) = channel();
        Self {
            slots: HashMap::new(),
            requests: workers(2, &sender, ctx, &Cancel::default()),
            sender,
            answers,
            web: None,
        }
    }

    pub fn web(&mut self, ctx: &Context, epic: &Arc<Epic>, url: &str) -> Option<TextureHandle> {
        let mut hasher = DefaultHasher::new();
        url.hash(&mut hasher);
        let (epic, sender) = (epic.clone(), &self.sender);
        let web = self.web.get_or_insert_with(|| {
            let stop = Cancel::default();
            let requests = workers(4, sender, ctx, &stop);
            Web { requests, stop }
        });
        let source = || Source::Web(epic, url.to_string());
        slot(&mut self.slots, &web.requests, ctx, hasher.finish(), source)
    }

    pub fn leave_web(&mut self) {
        if let Some(web) = self.web.take() {
            web.stop.cancel();
            self.slots.clear();
        }
    }

    pub fn get(&mut self, ctx: &Context, project: &Project) -> Option<TextureHandle> {
        let thumbnail = project.thumbnail.as_ref()?;
        self.load(ctx, key(thumbnail), thumbnail)
    }

    pub fn load(
        &mut self,
        ctx: &Context,
        key: u64,
        thumbnail: &Thumbnail,
    ) -> Option<TextureHandle> {
        let source = || Source::Known(thumbnail.clone());
        slot(&mut self.slots, &self.requests, ctx, key, source)
    }

    pub fn poll(&mut self, ctx: &Context) {
        while let Ok((key, image)) = self.answers.try_recv() {
            let texture = image.map(|image| {
                ctx.load_texture(format!("thumb-{key}"), image, TextureOptions::LINEAR)
            });
            if let Some(slot) = self.slots.get_mut(&key) {
                slot.texture = texture;
            }
        }
        if self.slots.len() > KEPT {
            let recent = ctx.cumulative_pass_nr().saturating_sub(2);
            let mut old: Vec<_> = self
                .slots
                .iter()
                .filter(|(_, slot)| slot.used < recent)
                .map(|(key, slot)| (slot.used, *key))
                .collect();
            old.sort_unstable();
            old.truncate(self.slots.len() - KEPT);
            for (_, key) in old {
                self.slots.remove(&key);
            }
        }
    }

    pub fn reload(&mut self) {
        for slot in self.slots.values_mut() {
            slot.fresh = false;
        }
    }
}

fn slot(
    slots: &mut HashMap<u64, Slot>,
    requests: &Sender<Request>,
    ctx: &Context,
    key: u64,
    source: impl FnOnce() -> Source,
) -> Option<TextureHandle> {
    let slot = slots.entry(key).or_insert(Slot {
        texture: None,
        fresh: false,
        used: 0,
    });
    slot.used = ctx.cumulative_pass_nr();
    if !slot.fresh {
        slot.fresh = true;
        let _ = requests.send((key, source()));
    }
    slot.texture.clone()
}

fn load(thumbnail: &Thumbnail) -> Option<ColorImage> {
    let bytes = match thumbnail {
        Thumbnail::File(path) => fs::read(path).ok()?,
        Thumbnail::Data(data) => {
            let (_, encoded) = data.split_once("base64,")?;
            BASE64_STANDARD.decode(encoded.trim()).ok()?
        }
    };
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    reader.limits(limits);
    let image = reader
        .decode()
        .ok()?
        .resize_to_fill(SIZE.0, SIZE.1, FilterType::Triangle)
        .into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [SIZE.0 as usize, SIZE.1 as usize],
        &image,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_files_and_data_and_ignores_broken_images() {
        let icon = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icon.png");
        let file = load(&Thumbnail::File(icon.into())).unwrap();
        assert_eq!(file.resolution(), [SIZE.0 as usize, SIZE.1 as usize]);
        let data = crate::library::thumbnail_data(icon.as_ref()).unwrap();
        assert_eq!(
            load(&Thumbnail::Data(data)).unwrap().pixels(),
            file.pixels()
        );
        assert!(load(&Thumbnail::Data("data:image/png;base64,AAAA".into())).is_none());
        assert!(load(&Thumbnail::File("missing.png".into())).is_none());
    }
}
