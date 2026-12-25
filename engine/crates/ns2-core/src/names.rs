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

/// Why this computer cannot store `rel`, a path with `/` between its parts. A console takes names Windows does not.
pub fn unstorable(rel: &str, windows: bool) -> Option<String> {
    let bad = |part: &str| {
        let stem = part.split('.').next().unwrap_or_default().to_ascii_uppercase();
        let port = |s: &str| s.len() == 4 && (s.starts_with("COM") || s.starts_with("LPT")) && s.as_bytes()[3].is_ascii_digit();
        if windows {
            part.chars().any(|c| c < ' ' || "\\:*?\"<>|".contains(c))
                || part.ends_with(['.', ' '])
                || ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
                || port(&stem)
                || part.encode_utf16().count() > 255
        } else {
            part.len() > 255
        }
    };
    rel.split('/').find(|p| bad(p)).map(|p| format!("this computer cannot store a file named {p:?}: rename it on the console"))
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

/// A list for a message: the first few, and how many more.
pub fn some(all: &[String]) -> String {
    let more = all.len().saturating_sub(5);
    let first = all[..all.len() - more].join(", ");
    if more > 0 { format!("{first} and {more} more") } else { first }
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

    #[test]
    fn names_this_computer_refuses() {
        let no = |s: &str, windows| unstorable(s, windows).is_some();
        for name in ["a/b. ", "a./b", "nul.txt", "x/COM1", "12:30", &"x".repeat(256)] {
            assert!(no(name, true), "{name}");
        }
        assert!(!no("nul.txt", false) && !no("a. ", false) && no(&"金".repeat(86), false));
        assert!(!no("switch/金庸 (v1.0) [x].nro", true) && !no("console/common", true) && !no(&"金".repeat(85), false));
    }

    #[test]
    fn a_long_list_is_cut_short() {
        let all: Vec<String> = (1..=7).map(|n| n.to_string()).collect();
        assert_eq!(some(&all[..5]), "1, 2, 3, 4, 5");
        assert_eq!(some(&all), "1, 2, 3, 4, 5 and 2 more");
    }
}
