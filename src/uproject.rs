use crate::{
    Code, Error,
    files::{ProjectDir, TextFile},
};
use serde::Serialize;
use serde_json::Value;
use std::{ops::Range, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PluginReference {
    pub name: String,
    pub enabled: bool,
}

pub struct Uproject {
    file: TextFile,
    text: String,
}

impl Uproject {
    pub fn open(project: &ProjectDir) -> Result<Self, Error> {
        let (file, text) = TextFile::open(project.file.clone())?;
        let project = Self { file, text };
        let value = project.value()?;
        let plugins = &value["Plugins"];
        let listed = value.get("Plugins").is_none() || plugins.is_array();
        if !value.is_object() || !listed {
            return Err(project.corrupt("unexpected structure"));
        }
        Ok(project)
    }

    pub fn association(&self) -> Result<String, Error> {
        let value = self.value()?;
        Ok(value["EngineAssociation"]
            .as_str()
            .unwrap_or_default()
            .to_string())
    }

    pub fn set_association(&mut self, association: &str) {
        self.set_member(root(&self.text), "EngineAssociation", &quote(association));
    }

    pub fn plugins(&self) -> Result<Vec<PluginReference>, Error> {
        let value = self.value()?;
        let items = value["Plugins"].as_array().into_iter().flatten();
        Ok(items
            .filter_map(|item| {
                Some(PluginReference {
                    name: item["Name"].as_str()?.to_string(),
                    enabled: item["Enabled"] == true,
                })
            })
            .collect())
    }

    pub fn set_plugin(&mut self, name: &str, enabled: bool) {
        let known = self.plugin_items(name);
        for item in known.iter().rev() {
            self.set_member(item.start, "Enabled", &enabled.to_string());
        }
        if !known.is_empty() {
            return;
        }
        let newline = self.newline();
        let name = quote(name);
        let list = match self.plugin_list() {
            Some(list) => list,
            None => {
                self.set_member(root(&self.text), "Plugins", "[]");
                self.plugin_list().expect("the member was just added")
            }
        };
        self.insert(list, |indent| match indent {
            Some(indent) => format!(
                "{{{newline}{indent}\t\"Name\": {name},{newline}{indent}\t\"Enabled\": {enabled}{newline}{indent}}}"
            ),
            None => format!("{{\"Name\": {name}, \"Enabled\": {enabled}}}"),
        });
    }

    pub fn remove_plugin(&mut self, name: &str) {
        for item in self.plugin_items(name).into_iter().rev() {
            let Some(list) = self.plugin_list() else {
                return;
            };
            let (items, close) = children(&self.text, list);
            let Some(index) = items.iter().position(|known| *known == item) else {
                return;
            };
            let span = match (items.get(index + 1), index.checked_sub(1)) {
                (Some(next), _) => item.start..next.start,
                (None, Some(previous)) => items[previous].end..item.end,
                (None, None) => list + 1..close,
            };
            self.text.replace_range(span, "");
        }
    }

    pub fn save(&mut self) -> Result<(), Error> {
        self.value()?;
        self.file.save(&self.text)
    }

    pub fn back_up(&self) -> Result<PathBuf, Error> {
        self.file.back_up()
    }

    fn corrupt(&self, detail: impl std::fmt::Display) -> Error {
        Error::new(Code::FileCorrupt, self.file.path(), detail)
    }

    fn value(&self) -> Result<Value, Error> {
        serde_json::from_str(&self.text).map_err(|error| self.corrupt(error))
    }

    fn newline(&self) -> &'static str {
        if self.text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        }
    }

    fn plugin_list(&self) -> Option<usize> {
        member(&self.text, root(&self.text), "Plugins").map(|value| value.start)
    }

    fn plugin_items(&self, name: &str) -> Vec<Range<usize>> {
        let Some(list) = self.plugin_list() else {
            return Vec::new();
        };
        let mut items = children(&self.text, list).0;
        items.retain(|item| {
            serde_json::from_str::<Value>(&self.text[item.clone()]).is_ok_and(|item| {
                item["Name"]
                    .as_str()
                    .is_some_and(|known| known.eq_ignore_ascii_case(name))
            })
        });
        items
    }

    fn set_member(&mut self, object: usize, name: &str, value: &str) {
        match member(&self.text, object, name) {
            Some(span) => self.text.replace_range(span, value),
            None => self.insert(object, |_| format!("{}: {value}", quote(name))),
        }
    }

    fn insert(&mut self, open: usize, part: impl Fn(Option<&str>) -> String) {
        let (items, close) = children(&self.text, open);
        if let Some(last) = items.last() {
            let before = &self.text[..last.start];
            let space = &before[before.trim_end().len()..];
            let part = part(space.rsplit_once('\n').map(|(_, indent)| indent));
            let addition = format!(",{space}{part}");
            self.text.insert_str(last.end, &addition);
            return;
        }
        let newline = self.newline();
        let line = self.text[..open].rsplit('\n').next().unwrap_or_default();
        let indent = &line[..line.len() - line.trim_start().len()];
        let part = part(Some(&format!("{indent}\t")));
        let body = format!("{newline}{indent}\t{part}{newline}{indent}");
        self.text.replace_range(open + 1..close, &body);
    }
}

fn quote(text: &str) -> String {
    Value::from(text).to_string()
}

fn root(text: &str) -> usize {
    text.len() - text.trim_start().len()
}

fn children(text: &str, open: usize) -> (Vec<Range<usize>>, usize) {
    let bytes = text.as_bytes();
    let (mut items, mut start) = (Vec::new(), open + 1);
    let (mut depth, mut quoted, mut index) = (0, false, open + 1);
    while let Some(byte) = bytes.get(index) {
        match byte {
            b'\\' if quoted => index += 1,
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth > 0 => depth -= 1,
            b',' | b'}' | b']' if depth == 0 => {
                let item = &text[start..index];
                let trimmed = item.trim();
                if !trimmed.is_empty() {
                    let first = start + item.len() - item.trim_start().len();
                    items.push(first..first + trimmed.len());
                }
                if *byte != b',' {
                    break;
                }
                start = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    (items, index)
}

fn member(text: &str, object: usize, name: &str) -> Option<Range<usize>> {
    children(text, object).0.into_iter().rev().find_map(|item| {
        let mut keys = serde_json::Deserializer::from_str(&text[item.clone()]).into_iter();
        let key: String = keys.next()?.ok()?;
        let rest = &text[item.start + keys.byte_offset()..item.end];
        let value = rest.trim_start().strip_prefix(':')?.trim_start();
        (key == name).then(|| item.end - value.len()..item.end)
    })
}
