use crate::{
    Code, Error,
    detect::{Reporter, walk::list},
    files::ProjectDir,
    text,
    uproject::{PluginReference, Uproject},
};
use serde::Serialize;
use serde_json::Value;
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginSource {
    Engine,
    Project,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plugin {
    pub name: String,
    pub friendly_name: String,
    pub description: String,
    pub category: String,
    pub version: String,
    pub created_by: String,
    pub enabled_by_default: bool,
    pub experimental: bool,
    pub beta: bool,
    pub can_contain_content: bool,
    pub modules: Vec<String>,
    pub path: PathBuf,
    pub icon: Option<PathBuf>,
    pub source: PluginSource,
}

impl Plugin {
    fn read(file: &Path, source: PluginSource) -> Result<Self, Error> {
        let text = text::read(file).map_err(|error| Error::new(Code::SourceRead, file, error))?;
        let data: Value = serde_json::from_str(&text)
            .or_else(|_| serde_json::from_str(&without_trailing_commas(&text)))
            .map_err(|error| Error::new(Code::SourceCorrupt, file, error))?;
        let string = |key: &str| data[key].as_str().unwrap_or_default().to_string();
        let name = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let path = file.parent().unwrap_or(file).to_path_buf();
        let icons = [
            path.join("Resources").join("Icon128.png"),
            path.join(format!("{name}.png")),
        ];
        let modules = data["Modules"].as_array().into_iter().flatten();
        Ok(Self {
            friendly_name: Some(string("FriendlyName"))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| name.clone()),
            description: string("Description"),
            category: string("Category"),
            version: string("VersionName"),
            created_by: string("CreatedBy"),
            enabled_by_default: data["EnabledByDefault"]
                .as_bool()
                .unwrap_or(source == PluginSource::Project),
            experimental: data["IsExperimentalVersion"] == true,
            beta: data["IsBetaVersion"] == true,
            can_contain_content: data["CanContainContent"] == true,
            modules: modules
                .filter_map(|module| Some(module["Name"].as_str()?.to_string()))
                .collect(),
            icon: icons.into_iter().find(|icon| icon.is_file()),
            name,
            path,
            source,
        })
    }

    pub fn is_enabled(&self, references: &[PluginReference]) -> bool {
        references
            .iter()
            .find(|item| item.name.eq_ignore_ascii_case(&self.name))
            .map_or(self.enabled_by_default, |item| item.enabled)
    }
}

pub fn engine_plugins(engine: &Path, reporter: &Reporter<Plugin>) -> (Vec<Plugin>, Vec<Error>) {
    let folder = engine.join("Engine").join("Plugins");
    scan(folder, PluginSource::Engine, reporter)
}

pub fn project_plugins(project: &Path, reporter: &Reporter<Plugin>) -> (Vec<Plugin>, Vec<Error>) {
    let folder = project.with_file_name("Plugins");
    scan(folder, PluginSource::Project, reporter)
}

fn scan(
    folder: PathBuf,
    source: PluginSource,
    reporter: &Reporter<Plugin>,
) -> (Vec<Plugin>, Vec<Error>) {
    let (mut plugins, mut errors) = (Vec::new(), Vec::new());
    let mut pending = vec![folder];
    let mut directories = 0;
    while let Some(folder) = pending.pop() {
        if reporter.cancel.is_cancelled() {
            break;
        }
        let entries = match list(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => {
                errors.push(Error::new(Code::ScanDirectory, folder, error));
                continue;
            }
        };
        directories += 1;
        reporter.progress(directories, &folder);
        let mut found = false;
        for entry in &entries {
            if entry.is_file && entry.name.ends_with(".uplugin") {
                found = true;
                match Plugin::read(&entry.path, source) {
                    Ok(plugin) => {
                        reporter.found(plugin.clone());
                        plugins.push(plugin);
                    }
                    Err(error) => errors.push(error),
                }
            }
        }
        if !found {
            let folders = entries
                .into_iter()
                .filter(|entry| entry.is_dir && !entry.name.starts_with('.'));
            pending.extend(folders.map(|entry| entry.path));
        }
    }
    plugins.sort_by_cached_key(|plugin| (plugin.friendly_name.to_lowercase(), plugin.path.clone()));
    (plugins, errors)
}

pub fn plugin_references(project: &Path) -> Result<Vec<PluginReference>, Error> {
    Uproject::open(&ProjectDir::open(project)?)?.plugins()
}

pub fn set_plugin(project: &Path, name: &str, enabled: Option<bool>) -> Result<(), Error> {
    let name = name.trim();
    if name.is_empty() || name.contains(|c: char| c.is_control() || r#"/\:"#.contains(c)) {
        return Err(Error::new(Code::InvalidName, name, "not a plugin name"));
    }
    let mut file = Uproject::open(&ProjectDir::open(project)?)?;
    match enabled {
        Some(enabled) => file.set_plugin(name, enabled),
        None => file.remove_plugin(name),
    }
    file.save()
}

fn without_trailing_commas(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut comma = None;
    let (mut quoted, mut escaped) = (false, false);
    for c in text.chars() {
        if quoted {
            quoted = escaped || c != '"';
            escaped = c == '\\' && !escaped;
        } else if c == ',' {
            comma = Some(output.len());
        } else if !c.is_whitespace() {
            if let (Some(index), ']' | '}') = (comma, c) {
                output.remove(index);
            }
            comma = None;
            quoted = c == '"';
        }
        output.push(c);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::without_trailing_commas;

    #[test]
    fn drops_only_trailing_commas() {
        assert_eq!(
            without_trailing_commas(r#"{"a": [1, 2, ], "b": ",]\",}", }"#),
            r#"{"a": [1, 2 ], "b": ",]\",}" }"#
        );
    }
}
