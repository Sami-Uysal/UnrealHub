use crate::{
    Code, Error,
    files::{ProjectDir, TextFile},
};
use serde::Serialize;
use std::{fs, io, ops::Range, path::Path};

const PREFIXES: [char; 6] = ['+', '-', '.', '!', '@', '*'];
const RENDERER: &str = "/Script/Engine.RendererSettings";
const WINDOWS: &str = "/Script/WindowsTargetPlatform.WindowsTargetSettings";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    pub label: &'static str,
    pub section: &'static str,
    pub key: &'static str,
    pub values: &'static [&'static str],
}

const fn setting(
    label: &'static str,
    section: &'static str,
    key: &'static str,
    values: &'static [&'static str],
) -> Setting {
    Setting {
        label,
        section,
        key,
        values,
    }
}

pub const ENGINE_FILE: &str = "DefaultEngine.ini";
pub const QUICK_SETTINGS: [Setting; 7] = [
    setting(
        "config.rayTracing",
        RENDERER,
        "r.RayTracing",
        &["False", "True"],
    ),
    setting(
        "config.lumen",
        RENDERER,
        "r.Lumen.DiffuseIndirect.Allow",
        &["0", "1"],
    ),
    setting("config.nanite", RENDERER, "r.Nanite", &["0", "1"]),
    setting(
        "config.virtualShadowMaps",
        RENDERER,
        "r.Shadow.Virtual.Enable",
        &["0", "1"],
    ),
    setting(
        "config.antiAliasing",
        RENDERER,
        "r.AntiAliasingMethod",
        &["0", "1", "2", "4"],
    ),
    setting("config.vsync", RENDERER, "r.VSync", &["0", "1"]),
    setting(
        "config.rhi",
        WINDOWS,
        "DefaultGraphicsRHI",
        &[
            "DefaultGraphicsRHI_DX11",
            "DefaultGraphicsRHI_DX12",
            "DefaultGraphicsRHI_Vulkan",
        ],
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Line<'a> {
    Section {
        name: &'a str,
    },
    Property {
        prefix: Option<char>,
        key: &'a str,
        value: &'a str,
    },
    Comment {
        text: &'a str,
    },
    Blank,
}

impl<'a> Line<'a> {
    fn parse(line: &'a str) -> Self {
        let text = line.trim();
        if text.is_empty() {
            return Self::Blank;
        }
        if text.starts_with([';', '#']) || text.starts_with("//") {
            return Self::Comment { text };
        }
        let section = text
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'));
        if let Some(name) = section {
            return Self::Section { name };
        }
        let (key, value) = text.split_once('=').unwrap_or((text, ""));
        let prefix = key.chars().next().filter(|first| PREFIXES.contains(first));
        Self::Property {
            prefix,
            key: key[prefix.map_or(0, char::len_utf8)..].trim(),
            value: value.trim(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ini {
    lines: Vec<String>,
    newline: &'static str,
}

impl Ini {
    pub fn parse(text: &str) -> Self {
        let lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
        let newline = match lines.first() {
            Some(line) if line.ends_with("\r\n") => "\r\n",
            Some(line) if line.ends_with('\n') => "\n",
            _ if cfg!(windows) => "\r\n",
            _ => "\n",
        };
        Self { lines, newline }
    }

    pub fn text(&self) -> String {
        self.lines.concat()
    }

    pub fn lines(&self) -> impl DoubleEndedIterator<Item = Line<'_>> + ExactSizeIterator {
        self.lines.iter().map(|line| Line::parse(line))
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        let index = self.find(section, key)?;
        match Line::parse(&self.lines[index]) {
            Line::Property { value, .. } => Some(value),
            _ => None,
        }
    }

    pub fn set(&mut self, section: &str, key: &str, value: &str) -> Result<(), Error> {
        let value = value.trim();
        let line = format!("{key}={value}");
        let header = format!("[{section}]");
        single_line(&header)?;
        single_line(&line)?;
        let plain = Line::Property {
            prefix: None,
            key,
            value,
        };
        let named = Line::Section { name: section };
        if key.is_empty() || Line::parse(&line) != plain || Line::parse(&header) != named {
            return Err(invalid("not a plain section, key and value"));
        }
        if let Some(index) = self.find(section, key) {
            return self.set_value(index, value);
        }
        let Some(range) = self.sections(section).pop() else {
            if self
                .lines
                .last()
                .is_some_and(|line| !line.trim().is_empty())
            {
                self.insert_line(self.lines.len(), "")?;
            }
            self.insert_line(self.lines.len(), &header)?;
            return self.insert_line(self.lines.len(), &line);
        };
        let start = range.start;
        let last = range
            .rev()
            .find(|index| !self.lines[*index].trim().is_empty())
            .unwrap_or(start);
        self.insert_line(last + 1, &line)
    }

    pub fn set_value(&mut self, index: usize, value: &str) -> Result<(), Error> {
        single_line(value)?;
        let line = self.lines.get_mut(index).ok_or_else(missing)?;
        let body = line.trim_end();
        if !matches!(Line::parse(body), Line::Property { .. }) {
            return Err(invalid("not a property line"));
        }
        let end = body.len();
        match body.find('=') {
            Some(equals) => {
                let start = end - body[equals + 1..].trim_start().len();
                line.replace_range(start..end, value.trim());
            }
            None => line.insert_str(end, &format!("={}", value.trim())),
        }
        Ok(())
    }

    pub fn replace_line(&mut self, index: usize, text: &str) -> Result<(), Error> {
        single_line(text)?;
        let line = self.lines.get_mut(index).ok_or_else(missing)?;
        let end = content(line).len();
        line.replace_range(..end, text);
        Ok(())
    }

    pub fn insert_line(&mut self, index: usize, text: &str) -> Result<(), Error> {
        single_line(text)?;
        if index > self.lines.len() {
            return Err(missing());
        }
        if let Some(previous) = index.checked_sub(1).map(|index| &mut self.lines[index])
            && !previous.ends_with('\n')
        {
            previous.push_str(self.newline);
        }
        self.lines.insert(index, format!("{text}{}", self.newline));
        Ok(())
    }

    pub fn remove_lines(&mut self, range: Range<usize>) -> Result<(), Error> {
        if range.start > range.end || range.end > self.lines.len() {
            return Err(missing());
        }
        self.lines.drain(range);
        Ok(())
    }

    pub fn sections(&self, name: &str) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut open = false;
        for (index, line) in self.lines().enumerate() {
            if let Line::Section { name: found } = line {
                open = found.eq_ignore_ascii_case(name);
                if open {
                    ranges.push(index..index);
                }
            }
            if open && let Some(range) = ranges.last_mut() {
                range.end = index + 1;
            }
        }
        ranges
    }

    pub fn set_text(&mut self, text: &str) {
        let mut next: Vec<String> = text
            .split_inclusive('\n')
            .map(|line| match line.strip_suffix('\n') {
                Some(_) => format!("{}{}", content(line), self.newline),
                None => line.to_string(),
            })
            .collect();
        let same = |old: &String, new: &String| {
            content(old) == content(new) && old.ends_with('\n') == new.ends_with('\n')
        };
        let start = self
            .lines
            .iter()
            .zip(&next)
            .take_while(|(old, new)| same(old, new))
            .count();
        let end = self.lines[start..]
            .iter()
            .rev()
            .zip(next[start..].iter().rev())
            .take_while(|(old, new)| same(old, new))
            .count();
        let kept = self.lines.len() - end;
        let changed = next.drain(start..next.len() - end);
        self.lines.splice(start..kept, changed);
    }

    fn find(&self, section: &str, key: &str) -> Option<usize> {
        self.sections(section).into_iter().flatten().rfind(|index| {
            matches!(
                Line::parse(&self.lines[*index]),
                Line::Property { prefix: None, key: found, .. } if found.eq_ignore_ascii_case(key)
            )
        })
    }
}

pub struct ConfigFile {
    pub ini: Ini,
    file: TextFile,
}

impl ConfigFile {
    pub fn list(project: &ProjectDir) -> Result<Vec<String>, Error> {
        let dir = project.inside("Config")?;
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(Error::new(Code::FileRead, dir, error)),
        };
        let mut names: Vec<_> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| is_config_name(name))
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        Ok(names)
    }

    pub fn open(project: &ProjectDir, name: &str) -> Result<Self, Error> {
        if !is_config_name(name) {
            return Err(Error::new(Code::UnsafePath, name, "not a config file name"));
        }
        let (file, text) = TextFile::open(project.inside(Path::new("Config").join(name))?)?;
        Ok(Self {
            ini: Ini::parse(&text),
            file,
        })
    }

    pub fn save(&mut self) -> Result<(), Error> {
        self.file.save(&self.ini.text())
    }
}

fn is_config_name(name: &str) -> bool {
    !name.contains(['/', '\\', ':'])
        && Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
}

fn content(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

fn invalid(detail: &str) -> Error {
    Error::new(Code::InvalidValue, "", detail)
}

fn missing() -> Error {
    invalid("no such line")
}

fn single_line(text: &str) -> Result<(), Error> {
    if text.contains(['\r', '\n', '\0']) {
        Err(invalid("line breaks are not allowed"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = concat!(
        "; top\r\n",
        "[URL]\n",
        "GameName = Old  \r\n",
        "\r\n",
        "[/Script/Engine.RendererSettings]\r\n",
        "r.Nanite=0\r\n",
        "r.Nanite=1\r\n",
        "+Paths=(A=\"x\",B=1)\r\n",
        "-Paths=b\r\n",
        ".Paths=c\r\n",
        "!Paths=ClearArray\r\n",
        "\r\n",
        "[Empty]\r\n",
        "Bare\r\n",
        "Last=\"a=b\"",
    );

    #[test]
    fn keeps_untouched_lines_identical() {
        let mut ini = Ini::parse(TEXT);
        assert_eq!(ini.text(), TEXT);
        assert_eq!(ini.get("url", "gamename"), Some("Old"));
        assert_eq!(ini.get(RENDERER, "r.nanite"), Some("1"));
        assert_eq!(ini.get(RENDERER, "Paths"), None);
        assert_eq!(ini.get("Empty", "Last"), Some("\"a=b\""));
        assert_eq!(
            ini.lines().nth(7),
            Some(Line::Property {
                prefix: Some('+'),
                key: "Paths",
                value: "(A=\"x\",B=1)"
            })
        );

        ini.set("URL", "GameName", "New").unwrap();
        ini.set(RENDERER, "r.Nanite", "0").unwrap();
        ini.set(RENDERER, "r.VSync", "1").unwrap();
        ini.set("Added", "Key", "").unwrap();
        ini.set_value(8, "z").unwrap();
        let expected = TEXT
            .replace("= Old  ", "= New  ")
            .replace("r.Nanite=1", "r.Nanite=0")
            .replace("-Paths=b", "-Paths=z")
            .replace("ClearArray\r\n", "ClearArray\r\nr.VSync=1\r\n")
            + "\r\n\r\n[Added]\r\nKey=\r\n";
        assert_eq!(ini.text(), expected);
    }

    #[test]
    fn edits_lines_and_raw_text() {
        let mut ini = Ini::parse(TEXT);
        let shown = ini
            .text()
            .replace("\r\n", "\n")
            .replace("Bare", "Bare=1\nX");
        ini.set_text(&shown);
        assert_eq!(ini.text(), TEXT.replace("Bare", "Bare=1\r\nX"));
        ini.set_text(&TEXT.replace("\r\n", "\n"));
        assert_eq!(ini.text(), TEXT);

        ini.replace_line(1, "[Link]").unwrap();
        ini.remove_lines(ini.sections("Empty")[0].clone()).unwrap();
        let expected = TEXT.replace("[URL]", "[Link]");
        assert_eq!(ini.text(), expected[..expected.find("[Empty]").unwrap()]);
        ini.set_text("");
        assert_eq!(ini.text(), "");
    }

    #[test]
    fn refuses_values_that_would_break_the_file() {
        let mut ini = Ini::parse(TEXT);
        for (section, key, value) in [
            ("A", "k", "v\r\n[B]"),
            ("A]\n[B", "k", "v"),
            ("A", "k=x", "v"),
            ("A", "+k", "v"),
            ("A", ";k", "v"),
            ("A", "", "v"),
        ] {
            let error = ini.set(section, key, value).unwrap_err();
            assert_eq!(error.code, Code::InvalidValue, "{key}");
        }
        assert!(ini.set_value(0, "x").is_err() && ini.set_value(99, "x").is_err());
        assert!(ini.insert_line(0, "a\nb").is_err());
        assert!(ini.insert_line(99, "a").is_err());
        assert!(ini.remove_lines(3..99).is_err());
        assert_eq!(ini.text(), TEXT);
    }
}
