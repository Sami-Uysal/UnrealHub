use crate::{
    Code, Error,
    files::ProjectDir,
    paths,
    store::{
        self, CONFIG, Config, KANBAN, KanbanBoard, KanbanCard, KanbanList, NOTES, ProjectOverride,
        Store, TAGS, add_path, remove_path,
    },
};
use base64::{Engine, prelude::BASE64_STANDARD};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folders {
    Engines,
    Projects,
}

impl Folders {
    fn of(self, config: &mut Config) -> &mut Vec<String> {
        match self {
            Self::Engines => &mut config.engine_paths,
            Self::Projects => &mut config.project_paths,
        }
    }
}

impl Store {
    pub fn add_folder(&self, kind: Folders, folder: &Path) -> Result<Config, Error> {
        let folder = paths::absolute(folder);
        if !folder.is_dir() {
            return Err(Error::new(Code::FileRead, folder, "not a folder"));
        }
        self.update(&CONFIG, |config| {
            add_path(kind.of(config), &folder.to_string_lossy());
        })
    }

    pub fn remove_folder(&self, kind: Folders, folder: &str) -> Result<Config, Error> {
        self.update(&CONFIG, |config| remove_path(kind.of(config), folder))
    }

    pub fn add_project(&self, path: &Path) -> Result<Config, Error> {
        if path.is_dir() {
            return self.add_folder(Folders::Projects, path);
        }
        let project = ProjectDir::open(path)?;
        self.unhide_project(&project.file.to_string_lossy())?;
        self.add_folder(Folders::Projects, &project.dir)
    }

    pub fn edit_project(
        &self,
        project: &str,
        change: impl FnOnce(&mut ProjectOverride),
    ) -> Result<Config, Error> {
        self.update(&CONFIG, |config| {
            change(store::slot(&mut config.project_overrides, project));
        })
    }

    pub fn set_tags(&self, project: &str, tags: &[String]) -> Result<(), Error> {
        let mut unique: Vec<String> = Vec::new();
        for tag in tags.iter().map(|tag| tag.trim()) {
            if !tag.is_empty() && !unique.iter().any(|known| known == tag) {
                unique.push(tag.to_string());
            }
        }
        self.update(&TAGS, |all| *store::slot(all, project) = unique)
            .map(drop)
    }

    pub fn set_note(&self, project: &str, note: &str) -> Result<(), Error> {
        self.update(&NOTES, |notes| *store::slot(notes, project) = note.into())
            .map(drop)
    }

    pub fn board(&self, project: &str) -> Result<KanbanBoard, Error> {
        let boards = self.read(&KANBAN)?;
        Ok(store::find(&boards, project).cloned().unwrap_or_default())
    }

    pub fn edit_board(
        &self,
        project: &str,
        change: impl FnOnce(&mut KanbanBoard),
    ) -> Result<KanbanBoard, Error> {
        let boards = self.update(&KANBAN, |boards| change(store::slot(boards, project)))?;
        Ok(store::find(&boards, project).cloned().unwrap_or_default())
    }
}

impl KanbanBoard {
    pub fn add_list(&mut self, title: &str) -> Option<String> {
        let title = filled(title)?;
        let id = new_id("list");
        self.lists.push(KanbanList {
            id: id.clone(),
            title,
            ..KanbanList::default()
        });
        Some(id)
    }

    pub fn remove_list(&mut self, list: &str) {
        self.lists.retain(|item| item.id != list);
    }

    pub fn move_list(&mut self, list: &str, index: usize) {
        if let Some(from) = self.lists.iter().position(|item| item.id == list) {
            let item = self.lists.remove(from);
            self.lists.insert(index.min(self.lists.len()), item);
        }
    }

    pub fn add_card(&mut self, list: &str, title: &str, description: &str) -> Option<String> {
        let title = filled(title)?;
        let list = self.lists.iter_mut().find(|item| item.id == list)?;
        let id = new_id("card");
        list.cards.push(KanbanCard {
            id: id.clone(),
            title,
            description: filled(description),
            created_at: now().as_millis() as f64,
            ..KanbanCard::default()
        });
        Some(id)
    }

    pub fn edit_card(&mut self, card: &str, title: &str, description: &str) -> bool {
        let mut cards = self.lists.iter_mut().flat_map(|list| &mut list.cards);
        let (Some(title), Some(card)) = (filled(title), cards.find(|item| item.id == card)) else {
            return false;
        };
        card.title = title;
        card.description = filled(description);
        true
    }

    pub fn remove_card(&mut self, card: &str) -> Option<KanbanCard> {
        self.lists.iter_mut().find_map(|list| {
            let index = list.cards.iter().position(|item| item.id == card)?;
            Some(list.cards.remove(index))
        })
    }

    pub fn move_card(&mut self, card: &str, list: &str, index: usize) -> bool {
        let Some(target) = self.lists.iter().position(|item| item.id == list) else {
            return false;
        };
        let Some(card) = self.remove_card(card) else {
            return false;
        };
        let cards = &mut self.lists[target].cards;
        cards.insert(index.min(cards.len()), card);
        true
    }
}

pub fn thumbnail_data(image: &Path) -> Result<String, Error> {
    let bytes = fs::read(image).map_err(|error| Error::new(Code::FileRead, image, error))?;
    let kind = match bytes.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, 0xFF, ..] => "jpeg",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "webp",
        _ => return Err(Error::new(Code::FileCorrupt, image, "unknown image format")),
    };
    let data = BASE64_STANDARD.encode(&bytes);
    Ok(format!("data:image/{kind};base64,{data}"))
}

fn filled(text: &str) -> Option<String> {
    Some(text.trim())
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn now() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

fn new_id(kind: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{kind}-{:x}-{next:x}", now().as_micros())
}
