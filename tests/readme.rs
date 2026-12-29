//! The README installs a tag: it must be the one of this version.

#[test]
fn every_version_in_the_readme_is_the_version_of_the_crate() {
    let tag = concat!("v", env!("CARGO_PKG_VERSION"));
    let versions: Vec<&str> = include_str!("../README.md")
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .map(|word| word.trim_matches('.'))
        .filter(|word| {
            let mut numbers = word.trim_start_matches('v').split('.');
            word.matches('.').count() == 2 && numbers.all(|number| number.parse::<u32>().is_ok())
        })
        .collect();
    assert!(!versions.is_empty());
    assert!(
        versions.iter().all(|version| *version == tag),
        "{versions:?} instead of {tag}"
    );
}
