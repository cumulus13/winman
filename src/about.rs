//! Credits shown in the web footer, `--help`, docs and package metadata.

#[cfg(feature = "web")]
pub const AUTHOR: &str = "Hadi Cahyadi";
#[cfg(feature = "web")]
pub const EMAIL: &str = "cumulus13@gmail.com";
#[cfg(feature = "web")]
pub const REPO: &str = "https://github.com/cumulus13/winman";

#[cfg(test)]
mod tests {
    #[test]
    fn credits_are_consistent_everywhere() {
        let cargo = include_str!("../Cargo.toml");
        let license = include_str!("../LICENSE");
        let readme = include_str!("../README.md");
        let man1 = include_str!("../docs/man.1");
        for (name, text) in [
            ("Cargo.toml", cargo),
            ("README.md", readme),
            ("docs/man.1", man1),
            ("src/main.rs", include_str!("main.rs")),
        ] {
            assert!(
                text.contains("cumulus13@gmail.com"),
                "{name} lacks the author email"
            );
            assert!(
                text.contains("Hadi Cahyadi"),
                "{name} lacks the author name"
            );
        }
        assert!(license.contains("Hadi Cahyadi"));
    }
}
