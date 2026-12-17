mod mock;

use mock::{Answer, Server, noise};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    sync::{Arc, Mutex},
};
use unreal_hub::{
    Code,
    jobs::Control,
    update::{Release, Updates},
};

const LIST: &str = "/repos/Sami-Uysal/UnrealHub/releases";

fn serve(answer: impl Fn(u16) -> Answer + Send + Sync + 'static) -> Server {
    let port = Arc::new(Mutex::new(0));
    let own = port.clone();
    let server = Server::start(move |call| {
        assert!(call.agent.starts_with("UnrealHub/"));
        assert_eq!(call.authorization, "");
        let port = *own.lock().unwrap();
        match &*call.path {
            LIST => answer(port),
            "/file" => Answer(200, noise(1, 50_000), Vec::new()),
            "/moved" => Answer(302, Vec::new(), vec![("Location", "/file".into())]),
            "/away" => {
                let place = "https://example.com/file".to_string();
                Answer(302, Vec::new(), vec![("Location", place)])
            }
            _ => Answer::status(404),
        }
    });
    *port.lock().unwrap() = server.port;
    server
}

fn release(tag: &str, port: u16, path: &str) -> Value {
    let hash = mock::hex(&Sha256::digest(noise(1, 50_000)));
    json!({
        "tag_name": tag,
        "draft": false,
        "prerelease": tag.contains('-'),
        "body": "# New",
        "assets": [
            {"name": "latest.yml", "size": 1, "digest": null},
            {
                "name": format!("UnrealHub-Setup-{}.exe", &tag[1..]),
                "size": 50_000,
                "digest": format!("sha256:{hash}"),
                "browser_download_url": format!("http://127.0.0.1:{port}{path}"),
            },
        ],
    })
}

fn check(server: &Server, running: &str) -> Option<Release> {
    let updates = Updates::local(server.port, running);
    updates.check(&Control::default()).unwrap()
}

#[test]
fn the_newest_suitable_release_is_offered() {
    let server = serve(|port| {
        let mut draft = release("v9.0.0", port, "/file");
        draft["draft"] = true.into();
        let mut marked = release("v8.0.0", port, "/file");
        marked["prerelease"] = true.into();
        Answer::json(json!([
            draft,
            marked,
            release("v2.9.0", port, "/file"),
            release("v2.10.0", port, "/file"),
            release("v3.0.0-beta.2", port, "/file"),
            release("nightly", port, "/file"),
            {"tag_name": null},
            7,
        ]))
    });
    let found = check(&server, "2.0.0").unwrap();
    assert_eq!((&*found.version, &*found.notes), ("2.10.0", "# New"));
    assert_eq!(found.installer.unwrap().size, 50_000);
    assert_eq!(check(&server, "2.10.0"), None);
    let found = check(&server, "2.10.1-beta.1").unwrap();
    assert_eq!(found.version, "8.0.0");
    assert_eq!(check(&server, "8.0.0"), None);
}

#[test]
fn an_installer_without_a_hash_is_not_used() {
    for change in ["digest", "size", "name", "browser_download_url"] {
        let server = serve(move |port| {
            let mut release = release("v3.0.0", port, "/file");
            release["assets"][1][change] = match change {
                "digest" => "sha256:12".into(),
                "size" => (1u64 << 40).into(),
                "name" => "../UnrealHub-Setup-3.0.0.exe".into(),
                _ => Value::Null,
            };
            Answer::json(json!([release]))
        });
        let found = check(&server, "2.0.0").unwrap();
        assert_eq!(found.installer, None, "{change}");
    }
}

#[test]
fn bad_answers_are_errors() {
    for (status, body) in [
        (403, "{}"),
        (500, ""),
        (200, "<html>"),
        (200, "{}"),
        (302, ""),
    ] {
        let server = serve(move |_| Answer(status, body.into(), Vec::new()));
        let updates = Updates::local(server.port, "2.0.0");
        let error = updates.check(&Control::default()).unwrap_err();
        assert_eq!(error.code, Code::UpdateRefused, "{status} {body}");
    }
    let updates = Updates::local(1, "2.0.0");
    let error = updates.check(&Control::default()).unwrap_err();
    assert_eq!(error.code, Code::NetworkFailed);
}

#[test]
fn only_an_intact_installer_is_written() {
    let data = tempfile::tempdir().unwrap();
    let folder = data.path().join("updates");
    let get = |path: &'static str, change: fn(&mut Release), cancel: bool| {
        let server = serve(move |port| Answer::json(json!([release("v3.0.0", port, path)])));
        let mut found = check(&server, "2.0.0").unwrap();
        change(&mut found);
        let updates = Updates::local(server.port, "2.0.0");
        let control = Control::default();
        if cancel {
            control.cancel.cancel();
        }
        let installer = found.installer.unwrap();
        updates.download(&found.version, &installer, data.path(), &control)
    };
    let file = get("/moved", |_| {}, false).unwrap();
    assert_eq!(file, folder.join("UnrealHub-Setup-3.0.0.exe"));
    assert_eq!(fs::read(&file).unwrap(), noise(1, 50_000));

    type Case = (&'static str, fn(&mut Release), bool, Code);
    let cases: [Case; 6] = [
        ("/away", |_| {}, false, Code::UpdateRefused),
        ("/missing", |_| {}, false, Code::UpdateRefused),
        ("/file", |_| {}, true, Code::Cancelled),
        (
            "/file",
            |found| found.installer.as_mut().unwrap().size += 1,
            false,
            Code::DownloadCorrupt,
        ),
        (
            "/file",
            |found| found.installer.as_mut().unwrap().size -= 1,
            false,
            Code::UpdateRefused,
        ),
        (
            "/file",
            |found| found.installer.as_mut().unwrap().sha256 = "0".repeat(64),
            false,
            Code::DownloadCorrupt,
        ),
    ];
    for (path, change, cancel, code) in cases {
        let error = get(path, change, cancel).unwrap_err();
        assert_eq!(error.code, code, "{path}");
        assert!(!folder.exists(), "{path}");
    }
}
