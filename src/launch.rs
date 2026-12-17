use crate::{
    Code, Error,
    detect::{Engine, Locations, Resolver, association, find_editor},
    files::ProjectDir,
};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub fn split_arguments(text: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                current.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => arguments.extend(current.take()),
            c => current.get_or_insert_default().push(c),
        }
    }
    arguments.extend(current);
    arguments
}

pub fn project_editor(
    project: &Path,
    locations: &Locations,
    engines: &[Engine],
) -> Result<PathBuf, Error> {
    let association = association(project).unwrap_or_default();
    Resolver::new(locations)
        .engine_path(project, &association, engines)
        .and_then(|engine| find_editor(&engine))
        .ok_or_else(|| Error::new(Code::EngineMissing, project, association))
}

pub fn launch_project(
    project: &Path,
    locations: &Locations,
    engines: &[Engine],
    arguments: &[String],
) -> Result<(), Error> {
    let project = ProjectDir::open(project)?.file;
    match project_editor(&project, locations, engines) {
        Ok(editor) => spawn(editor_command(&editor, Some(&project), arguments), &editor),
        Err(_) if arguments.is_empty() => open(&project),
        Err(error) => Err(error),
    }
}

pub fn launch_engine(engine: &Path) -> Result<(), Error> {
    let editor =
        find_editor(engine).ok_or_else(|| Error::new(Code::EngineMissing, engine, "no editor"))?;
    spawn(editor_command(&editor, None, &[]), &editor)
}

pub fn editor_command(editor: &Path, project: Option<&Path>, arguments: &[String]) -> Command {
    let mut command = Command::new(editor);
    command.args(project);
    for argument in arguments {
        add_argument(&mut command, argument);
    }
    if let Some(folder) = editor.parent() {
        command.current_dir(folder);
    }
    command
}

#[cfg(windows)]
fn add_argument(command: &mut Command, argument: &str) {
    use std::os::windows::process::CommandExt;
    let plain = !argument.contains(char::is_whitespace) || argument.contains('"');
    match argument.split_once('=') {
        Some((key, value)) if !plain && !key.contains(char::is_whitespace) => {
            let slash = if value.ends_with('\\') { "\\" } else { "" };
            command.raw_arg(format!("{key}=\"{value}{slash}\""));
        }
        _ => {
            command.arg(argument);
        }
    }
}

#[cfg(not(windows))]
fn add_argument(command: &mut Command, argument: &str) {
    command.arg(argument);
}

pub fn logs_folder(project: &Path) -> Result<PathBuf, Error> {
    let project = ProjectDir::open(project)?;
    let logs = project.dir.join("Saved").join("Logs");
    Ok(if logs.is_dir() { logs } else { project.dir })
}

pub fn open(path: &Path) -> Result<(), Error> {
    run_shell(path, false)
}

pub fn show_in_folder(path: &Path) -> Result<(), Error> {
    run_shell(path, true)
}

fn run_shell(path: &Path, select: bool) -> Result<(), Error> {
    if !path.is_absolute() || !path.exists() {
        return Err(Error::new(Code::LaunchFailed, path, "path does not exist"));
    }
    spawn(shell_command(path, select), path)
}

#[cfg(windows)]
fn shell_command(path: &Path, select: bool) -> Command {
    use std::{ffi::OsString, os::windows::process::CommandExt};
    let mut argument = OsString::from(if select { "/select,\"" } else { "\"" });
    argument.push(path);
    argument.push("\"");
    let mut command = Command::new("explorer.exe");
    command.raw_arg(argument);
    command
}

#[cfg(target_os = "macos")]
fn shell_command(path: &Path, select: bool) -> Command {
    let mut command = Command::new("open");
    command.args(select.then_some("-R")).arg(path);
    command
}

#[cfg(all(unix, not(target_os = "macos")))]
fn shell_command(path: &Path, select: bool) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(if select {
        path.parent().unwrap_or(path)
    } else {
        path
    });
    command
}

fn spawn(mut command: Command, path: impl AsRef<OsStr>) -> Result<(), Error> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|error| Error::new(Code::LaunchFailed, Path::new(&path), error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_quotes_launch_arguments() {
        let arguments =
            split_arguments("  -game \t-ExecCmds=\"stat fps, r.X 1\" \"a b\" \"\" &calc");
        assert_eq!(
            arguments,
            ["-game", "-ExecCmds=stat fps, r.X 1", "a b", "", "&calc"]
        );
        assert_eq!(split_arguments("-x=\"open"), ["-x=open"]);
        assert!(split_arguments(" ").is_empty());

        let command = editor_command(
            Path::new("bin/Editor.exe"),
            Some(Path::new("My Game.uproject")),
            &arguments,
        );
        let passed: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect();
        let commands = if cfg!(windows) {
            "-ExecCmds=\"stat fps, r.X 1\""
        } else {
            "-ExecCmds=stat fps, r.X 1"
        };
        assert_eq!(
            passed,
            ["My Game.uproject", "-game", commands, "a b", "", "&calc"]
        );
    }
}
