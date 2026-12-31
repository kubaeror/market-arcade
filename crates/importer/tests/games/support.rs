use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use domain::content::{CONTENT_FILES, parse_content};
use domain::games::parse_games_artifact;
use tempfile::tempdir;

pub(super) fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

pub(super) fn load_domain_content(dir: &Path) -> domain::content::ContentBundle {
    let mut documents = BTreeMap::new();
    for stem in CONTENT_FILES {
        let path = dir.join("content").join(format!("{stem}.json"));
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
        documents.insert(stem.to_string(), text);
    }
    parse_content(&documents).expect("content parses under domain schema")
}

pub(super) fn make_temp_data_dir() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    fs::create_dir_all(&data).expect("create temp data dir");
    let source = data_dir();
    symlink(source.join("catalog.json"), data.join("catalog.json")).expect("symlink catalog");
    symlink(source.join("pricebook.json"), data.join("pricebook.json")).expect("symlink pricebook");
    symlink(source.join("content"), data.join("content")).expect("symlink content");
    let docs = tmp.path().join("docs");
    (tmp, data, docs)
}

pub(super) fn committed_artifact() -> domain::games::GamesArtifact {
    let text = fs::read_to_string(data_dir().join("games.json")).expect("read games.json");
    parse_games_artifact(&text).expect("games.json parses")
}
