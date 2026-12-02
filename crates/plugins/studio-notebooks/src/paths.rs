use studio_ports::notebooks::HubUserName;

const ENCODED_SEPARATORS: [&str; 5] = ["%2e", "%2f", "%5c", "%00", "%25"];

pub(crate) fn is_plain_segment(segment: &str) -> bool {
    let lower = segment.to_ascii_lowercase();
    !matches!(segment, "" | "." | "..")
        && !segment.contains(['\\', '\0'])
        && !ENCODED_SEPARATORS
            .iter()
            .any(|encoded| lower.contains(encoded))
}

pub(crate) fn plain_relative_path(path: &str) -> bool {
    let mut segments = path.split('/').peekable();
    while let Some(segment) = segments.next() {
        let last = segments.peek().is_none();
        if !(is_plain_segment(segment) || (last && segment.is_empty())) {
            return false;
        }
    }
    true
}

pub(crate) fn owned_server_path<'a>(path: &'a str, owner: &HubUserName) -> Option<&'a str> {
    let relative = path.strip_prefix("/jupyter/")?;
    let rest = relative
        .strip_prefix("user/")?
        .strip_prefix(owner.as_str())?
        .strip_prefix('/')?;
    plain_relative_path(rest).then_some(relative)
}

#[cfg(test)]
mod tests {
    use studio_ports::notebooks::HubUserName;

    use super::{owned_server_path, plain_relative_path};

    #[test]
    fn keeps_paths_inside_the_owners_server() -> Result<(), studio_ports::value::InvalidValue> {
        let owner = HubUserName::new("0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b")?;
        let own = "/jupyter/user/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";

        assert_eq!(
            owned_server_path(&format!("{own}/lab/tree/"), &owner),
            Some("user/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b/lab/tree/")
        );
        assert!(owned_server_path(&format!("{own}/"), &owner).is_some());
        for refused in [
            own.to_owned(),
            format!("{own}x/lab"),
            "/jupyter/user/someone-else/lab".to_owned(),
            "/jupyter/hub/api/users".to_owned(),
            format!("{own}/../someone-else/lab"),
            format!("{own}/./lab"),
            format!("{own}//lab"),
            format!("{own}/%2e%2e/someone-else/lab"),
            format!("{own}/%2E%2E%2Fsomeone-else"),
            format!("{own}/..%2fsomeone-else"),
            format!("{own}/%252e%252e/someone-else"),
            format!("{own}/lab%5c..%5c..%5chub"),
            format!("{own}/lab\\..\\hub"),
            format!("{own}/lab%00"),
            "/jupyter/user/%30190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b/lab".to_owned(),
        ] {
            assert_eq!(owned_server_path(&refused, &owner), None, "{refused}");
        }
        Ok(())
    }

    #[test]
    fn refuses_dot_segments_and_encoded_separators_in_relative_paths() {
        assert!(plain_relative_path("lab/index.html"));
        assert!(plain_relative_path("api/contents/all.json"));
        assert!(!plain_relative_path("../secrets"));
        assert!(!plain_relative_path("lab/../../secrets"));
        assert!(!plain_relative_path("lab/%2e%2e/secrets"));
        assert!(!plain_relative_path("/etc/passwd"));
    }
}
