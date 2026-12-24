//! File names the Switch 2's SD card cannot take. Checked before anything is sent: the console would
//! only find out in the middle of the job.
use std::collections::HashMap;

/// Why the card (exFAT or FAT32) would refuse `rel`, a path with `/` between its parts.
pub fn refused(rel: &str) -> Option<String> {
    for part in rel.split('/') {
        if let Some(c) = part.chars().find(|&c| c < ' ' || "\\:*?\"<>|".contains(c)) {
            return Some(format!("{rel:?}: an SD card file name cannot contain {c:?}"));
        }
        if part.encode_utf16().count() > 255 {
            return Some(format!("{rel:?}: a name on an SD card has at most 255 characters"));
        }
    }
    None
}

/// The first two paths that differ on this computer but are one file on the card, which ignores case.
pub fn clash<'a>(paths: impl Iterator<Item = &'a str>) -> Option<(&'a str, &'a str)> {
    let mut seen = HashMap::new();
    for p in paths {
        if let Some(other) = seen.insert(p.to_lowercase(), p) {
            return Some((other, p));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_card_refuses() {
        assert!(refused("saves/12:30.bin").is_some());
        assert!(refused("a\\b").is_some());
        assert!(refused("tab\there").is_some());
        assert!(refused(&"x".repeat(256)).is_some());
        assert_eq!(refused("switch/金庸 (v1.0) [x].nro"), None);
        assert_eq!(refused(&"金".repeat(255)), None);
    }

    #[test]
    fn names_that_are_one_file_on_the_card() {
        assert_eq!(clash(["a/B.txt", "c", "A/b.TXT"].into_iter()), Some(("a/B.txt", "A/b.TXT")));
        assert_eq!(clash(["a", "a/b", "ab"].into_iter()), None);
    }
}
