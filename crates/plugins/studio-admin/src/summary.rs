use uuid::Uuid;

const KNOWN: [(&str, &str, &str); 14] = [
    (
        "POST",
        "/api/auth/local/sign-in",
        "Signed in with a password",
    ),
    (
        "POST",
        "/api/auth/local/sign-in/emergency",
        "The emergency administrator signed in",
    ),
    ("POST", "/api/auth/sign-out", "Signed out"),
    ("GET", "/api/auth/oidc/callback", "Signed in with Microsoft"),
    (
        "POST",
        "/api/auth/oidc/trial/passed",
        "Single sign-on test passed",
    ),
    (
        "POST",
        "/api/auth/oidc/trial/failed",
        "Single sign-on test failed",
    ),
    ("PUT", "/api/admin/settings", "Changed the studio settings"),
    ("PUT", "/api/settings/sign-in", "Saved new sign-in settings"),
    (
        "POST",
        "/api/settings/sign-in/test",
        "Started a sign-in test",
    ),
    (
        "POST",
        "/api/settings/sign-in/turn-on",
        "Turned on the saved sign-in settings",
    ),
    (
        "PUT",
        "/api/settings/features/*",
        "Changed a feature's settings",
    ),
    ("PUT", "/api/settings/connections/*", "Changed a connection"),
    ("PUT", "/api/admin/contact", "Changed the help contact"),
    ("POST", "/api/booking/bookings", "Booked a GPU"),
];

const AREAS: [(&str, &str); 20] = [
    ("access", "roles and permissions"),
    ("admin", "administration"),
    ("auth", "sign-in"),
    ("booking", "GPU bookings"),
    ("chat", "chat"),
    ("clusterops", "the cluster console"),
    ("datasets", "datasets"),
    ("finetune", "fine-tuning"),
    ("gateway", "the class model gateway"),
    ("grading", "grading"),
    ("insights", "insights"),
    ("kaggle", "Kaggle"),
    ("labs", "labs"),
    ("models", "models"),
    ("monitoring", "GPU monitoring"),
    ("notebooks", "notebooks"),
    ("notifications", "notifications"),
    ("people", "people and batches"),
    ("queue", "the training queue"),
    ("releases", "releases"),
];

const ACTIONS: [(&str, &str); 30] = [
    ("acknowledge", "Acknowledged"),
    ("approve", "Approved"),
    ("assign", "Assigned"),
    ("cancel", "Cancelled"),
    ("check", "Checked"),
    ("close", "Closed"),
    ("copy", "Copied"),
    ("decline", "Declined"),
    ("disable", "Disabled"),
    ("enable", "Enabled"),
    ("end", "Ended"),
    ("endorse", "Supported"),
    ("export", "Exported"),
    ("extend", "Extended"),
    ("grant", "Granted"),
    ("hide", "Hid"),
    ("import", "Imported"),
    ("preview", "Previewed"),
    ("publish", "Published"),
    ("refuse", "Refused"),
    ("restore", "Restored"),
    ("retry", "Retried"),
    ("run", "Ran"),
    ("show", "Showed"),
    ("start", "Started"),
    ("stop", "Stopped"),
    ("submit", "Submitted"),
    ("test", "Tested"),
    ("turn-on", "Turned on"),
    ("upload", "Uploaded"),
];

pub(crate) fn summary(method: &str, path: &str, plugin: Option<&str>) -> String {
    if let Some((_, _, known)) = KNOWN
        .iter()
        .find(|(verb, address, _)| *verb == method && matches(address, path))
    {
        return (*known).to_owned();
    }
    let words: Vec<&str> = path
        .trim_start_matches("/api/")
        .split('/')
        .filter(|part| !part.is_empty() && !is_id(part))
        .collect();
    let area = plugin.and_then(|id| {
        AREAS
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, name)| *name)
    });
    let skip = usize::from(words.first().is_some_and(|first| Some(*first) == plugin));
    let rest = words.get(skip..).unwrap_or_default();
    let (action, nouns) = match rest.split_last() {
        Some((last, before)) if !before.is_empty() => ACTIONS
            .iter()
            .find(|(key, _)| key == last)
            .map_or((None, rest), |(_, done)| (Some(*done), before)),
        _ => (None, rest),
    };
    let thing = nouns
        .last()
        .map_or_else(|| "a setting".to_owned(), |noun| one(noun));
    let verb = action.unwrap_or(match method {
        "POST" => "Added",
        "PUT" | "PATCH" => "Changed",
        "DELETE" => "Removed",
        _ => "Used",
    });
    match area {
        Some(area) => format!("{verb} {thing} in {area}"),
        None => format!("{verb} {thing}"),
    }
}

fn matches(pattern: &str, path: &str) -> bool {
    pattern.strip_suffix('*').map_or(pattern == path, |prefix| {
        path.strip_prefix(prefix)
            .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
    })
}

fn is_id(part: &str) -> bool {
    Uuid::try_parse(part).is_ok() || part.chars().all(|c| c.is_ascii_digit())
}

fn one(noun: &str) -> String {
    let words = noun.replace(['-', '_'], " ");
    let single = match words.strip_suffix('s') {
        Some(stem) if !stem.ends_with('s') && !stem.is_empty() => stem.to_owned(),
        _ => words,
    };
    let single = if single == "cohort" {
        "batch".to_owned()
    } else {
        single
    };
    let sounds_like_you = single.starts_with("us") || single.starts_with("uni");
    let article = if single.starts_with(['a', 'e', 'i', 'o', 'u']) && !sounds_like_you {
        "an"
    } else {
        "a"
    };
    format!("{article} {single}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_article_by_sound() {
        assert_eq!(one("usage"), "a usage");
        assert_eq!(one("users"), "a user");
        assert_eq!(one("uploads"), "an upload");
    }

    #[test]
    fn names_known_changes_in_plain_words() {
        assert_eq!(
            summary("POST", "/api/auth/local/sign-in", Some("auth")),
            "Signed in with a password"
        );
        assert_eq!(
            summary("PUT", "/api/settings/features/booking", None),
            "Changed a feature's settings"
        );
    }

    #[test]
    fn reads_an_action_after_an_id() {
        assert_eq!(
            summary(
                "POST",
                "/api/monitoring/alerts/0193a3c2-7f00-7000-8000-000000000000/acknowledge",
                Some("monitoring"),
            ),
            "Acknowledged an alert in GPU monitoring"
        );
    }

    #[test]
    fn falls_back_to_the_method_and_the_last_noun() {
        assert_eq!(
            summary(
                "DELETE",
                "/api/labs/labs/0193a3c2-7f00-7000-8000-000000000000/team/0193a3c2-7f00-7000-8000-000000000001",
                Some("labs"),
            ),
            "Removed a team in labs"
        );
        assert_eq!(
            summary("POST", "/api/people/cohorts", Some("people")),
            "Added a batch in people and batches"
        );
    }
}
