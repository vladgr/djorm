use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let directory = env::temp_dir().join(format!(
            "djorm-discovery-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();
        Self(directory)
    }

    fn directory(&self, path: &str) {
        fs::create_dir_all(self.0.join(path)).unwrap();
    }

    fn file(&self, path: &str, source: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }

    fn generate(&self) -> io::Result<String> {
        generate(&self.0)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn discovers_nested_modules_and_tracks_added_and_removed_sources() {
    let fixture = Fixture::new();
    fixture.file("core/models/article.rs", "pub struct Article;");
    fixture.file("user/models/user.rs", "pub struct User;");
    let source = fixture.generate().unwrap();
    assert!(source.contains("pub mod core"));
    assert!(source.contains("pub mod user"));
    assert!(source.contains("pub mod article;"));
    assert!(source.contains("&[\"core\", \"user\"]"));

    fixture.file("core/models/audit/event.rs", "pub struct Event;");
    let source = fixture.generate().unwrap();
    assert!(source.contains("pub mod audit"));
    assert!(source.contains("pub mod event;"));

    fs::remove_file(fixture.0.join("user/models/user.rs")).unwrap();
    let source = fixture.generate().unwrap();
    assert!(!source.contains("pub mod user;"));
    assert!(source.contains("&[\"core\", \"user\"]"));
}

#[test]
fn includes_empty_apps_but_skips_hidden_entries_and_non_rust_files() {
    let fixture = Fixture::new();
    fixture.directory("empty");
    fixture.file(".ignored/models/ignored.rs", "");
    fixture.file("README.md", "apps");
    fixture.file("empty/models/README.md", "models");
    let source = fixture.generate().unwrap();
    assert!(source.contains("&[\"empty\"]"));
    assert!(!source.contains("ignored"));
    assert!(!source.contains("README"));
}

#[test]
fn handwritten_modules_own_their_children() {
    let fixture = Fixture::new();
    fixture.file("core/models/mod.rs", "#[cfg(test)] mod private;");
    fixture.file("core/models/private.rs", "");
    let source = fixture.generate().unwrap();
    assert!(source.contains("mod.rs"));
    assert!(!source.contains("pub mod private;"));

    fs::remove_file(fixture.0.join("core/models/mod.rs")).unwrap();
    fixture.file("core/models.rs", "mod private;");
    let source = fixture.generate().unwrap();
    assert!(source.contains("models.rs"));
    assert!(!source.contains("pub mod private;"));
}

#[test]
fn rejects_ambiguous_module_layouts() {
    let fixture = Fixture::new();
    fixture.file("core/models.rs", "");
    fixture.file("core/models/mod.rs", "");
    let error = fixture.generate().unwrap_err();
    assert!(error
        .to_string()
        .contains("Both models.rs and models/mod.rs"));
}

#[test]
fn module_names_are_checked_and_keywords_are_escaped() {
    let fixture = Fixture::new();
    fixture.file("type/models/match.rs", "");
    let source = fixture.generate().unwrap();
    assert!(source.contains("pub mod r#type"));
    assert!(source.contains("pub mod r#match;"));
    fixture.directory("invalid-app");
    assert!(fixture
        .generate()
        .unwrap_err()
        .to_string()
        .contains("not a valid Rust module name"));
}

#[test]
fn standalone_app_files_need_app_directories() {
    let fixture = Fixture::new();
    fixture.file("core.rs", "");
    assert!(fixture
        .generate()
        .unwrap_err()
        .to_string()
        .contains("must be a directory"));
}
