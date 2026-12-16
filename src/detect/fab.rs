use super::Locations;
use crate::{Code, Error, text};
use serde::Serialize;
use serde_json::Value;
use std::{io::ErrorKind, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FabDownload {
    pub id: String,
    pub title: String,
    pub path: PathBuf,
    pub size: u64,
}

pub fn fab_downloads(locations: &Locations) -> Result<Vec<FabDownload>, Error> {
    let Some(file) = locations.epic_dir().map(|dir| dir.join("fab.jsonl")) else {
        return Ok(Vec::new());
    };
    match text::read(&file) {
        Ok(text) => Ok(parse(&text)
            .into_iter()
            .filter(|download| download.path.exists())
            .collect()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(Error::new(Code::SourceRead, file, error)),
    }
}

fn parse(text: &str) -> Vec<FabDownload> {
    let mut downloads = Vec::new();
    for item in text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
    {
        let Some(id) = item["uid"].as_str() else {
            continue;
        };
        for download in item["downloads"].as_array().into_iter().flatten() {
            if let (Some(true), Some(path)) =
                (download["complete"].as_bool(), download["path"].as_str())
                && !path.is_empty()
            {
                downloads.push(FabDownload {
                    id: id.to_string(),
                    title: item["title"].as_str().unwrap_or(id).to_string(),
                    path: path.into(),
                    size: download["cache_size"].as_f64().unwrap_or(0.0) as u64,
                });
            }
        }
    }
    downloads
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_complete_downloads_only() {
        let text = concat!(
            r#"{"version":1,"entries":1}"#,
            "\n",
            r#"{"uid":"a","title":"Trees","downloads":[{"path":"D:\\Vault\\TreesV1","cache_size":5,"complete":true},{"path":"D:\\Vault\\Half","complete":false}]}"#,
            "\n{broken\n\n"
        );
        assert_eq!(
            parse(text),
            [FabDownload {
                id: "a".into(),
                title: "Trees".into(),
                path: r"D:\Vault\TreesV1".into(),
                size: 5
            }]
        );
    }
}
