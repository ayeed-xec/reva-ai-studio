use std::collections::BTreeSet;
use std::net::Ipv4Addr;

use serde_json::{Map, Value};
use studio_extension::manifest::Manifest;

use crate::cron::Cron;
use crate::permissions;

pub const HOST_EVENTS: [&str; 2] = ["grading.released", "labs.published"];

const FIELDS: [&str; 10] = [
    "protocol",
    "id",
    "name",
    "version",
    "base_url",
    "permissions",
    "pages",
    "routes",
    "events",
    "schedules",
];
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];
const RESERVED_PATHS: [&str; 2] = ["/healthz", "/plugin.json"];
const RESERVED_IDS: [&str; 3] = ["ext", "shell", "extensions"];

type Check = fn(&Value) -> bool;

struct Field {
    name: &'static str,
    check: Check,
    rule: &'static str,
}

const PAGE: [Field; 4] = [
    Field {
        name: "path",
        check: is_path,
        rule: PATH_RULE,
    },
    Field {
        name: "label",
        check: |value| text_between(value, 1, 40),
        rule: "1 to 40 characters",
    },
    Field {
        name: "section",
        check: |value| text_between(value, 1, 40),
        rule: "1 to 40 characters",
    },
    Field {
        name: "permission",
        check: is_permission,
        rule: PERMISSION_RULE,
    },
];

const ROUTE: [Field; 3] = [
    Field {
        name: "method",
        check: |value| {
            value
                .as_str()
                .is_some_and(|method| METHODS.contains(&method))
        },
        rule: "one of GET, POST, PUT, PATCH or DELETE",
    },
    Field {
        name: "path",
        check: is_path,
        rule: PATH_RULE,
    },
    Field {
        name: "permission",
        check: is_permission,
        rule: PERMISSION_RULE,
    },
];

const EVENT: [Field; 2] = [
    Field {
        name: "event",
        check: |value| value.as_str().is_some_and(is_event_name),
        rule: "<source>.<name> in lowercase, such as labs.published",
    },
    Field {
        name: "path",
        check: is_path,
        rule: PATH_RULE,
    },
];

const SCHEDULE: [Field; 3] = [
    Field {
        name: "name",
        check: |value| {
            value
                .as_str()
                .is_some_and(|name| name.len() <= 40 && is_lower_word(name, b"_"))
        },
        rule: "up to 40 lowercase letters, digits or underscores, starting with a letter",
    },
    Field {
        name: "cron",
        check: |value| value.as_str().is_some_and(is_cron_shape),
        rule: "five time fields separated by single spaces",
    },
    Field {
        name: "path",
        check: is_path,
        rule: PATH_RULE,
    },
];

const PATH_RULE: &str = "a path such as /hello or /items/{id}, not /healthz or /plugin.json";
const PERMISSION_RULE: &str = "one of the permissions the protocol lists";

pub fn read(value: &Value) -> Result<Manifest, Vec<String>> {
    let Some(object) = value.as_object() else {
        return Err(vec![
            "The add-on description is not a JSON object.".to_owned(),
        ]);
    };
    let mut problems: Vec<String> = object
        .keys()
        .filter(|key| !FIELDS.contains(&key.as_str()))
        .map(|key| format!("It has a field the protocol does not define: {key}."))
        .collect();
    let top: [(&str, Check, &str); 6] = [
        ("protocol", |value| value.as_str() == Some("v1"), "v1"),
        (
            "id",
            |value| {
                value
                    .as_str()
                    .is_some_and(|id| (2..=32).contains(&id.len()) && is_lower_word(id, b""))
            },
            "2 to 32 lowercase letters and digits, starting with a letter",
        ),
        (
            "name",
            |value| text_between(value, 1, 60),
            "1 to 60 characters",
        ),
        (
            "version",
            |value| value.as_str().is_some_and(is_version),
            "a version such as 1.0.0",
        ),
        (
            "base_url",
            |value| value.as_str().is_some_and(is_base_url),
            "an http or https address with no trailing slash, query or credentials",
        ),
        (
            "permissions",
            is_permission_list,
            "a list of different permissions the protocol lists",
        ),
    ];
    for (name, check, rule) in top {
        match object.get(name) {
            None => problems.push(format!("It has no {name}.")),
            Some(value) if !check(value) => problems.push(format!("Its {name} must be {rule}.")),
            Some(_) => {}
        }
    }
    for (name, fields) in [
        ("pages", &PAGE[..]),
        ("routes", &ROUTE[..]),
        ("events", &EVENT[..]),
        ("schedules", &SCHEDULE[..]),
    ] {
        check_items(object, name, fields, &mut problems);
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    serde_json::from_value(value.clone()).map_err(|error| {
        vec![format!(
            "The add-on description could not be read: {error}."
        )]
    })
}

pub fn host_problems(
    manifest: &Manifest,
    taken_ids: &[String],
    installed: &[String],
) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(problem) = address_problem(&manifest.base_url) {
        problems.push(problem);
    }
    let requested: BTreeSet<&str> = manifest.permissions.iter().map(String::as_str).collect();
    let guarded = manifest
        .pages
        .iter()
        .map(|page| (&page.path, &page.permission))
        .chain(
            manifest
                .routes
                .iter()
                .map(|route| (&route.path, &route.permission)),
        );
    for (path, permission) in guarded {
        if !requested.contains(permission.as_str()) {
            problems.push(format!(
                "{path} needs {permission}, which the add-on does not ask for."
            ));
        }
    }
    let mut routes = BTreeSet::new();
    for route in &manifest.routes {
        if !routes.insert((route.method.as_str(), route.path.as_str())) {
            problems.push(format!("{} {} is listed twice.", route.method, route.path));
        }
    }
    for page in &manifest.pages {
        if routes.contains(&("GET", page.path.as_str())) {
            problems.push(format!("{} is both a page and a GET route.", page.path));
        }
    }
    if RESERVED_IDS.contains(&manifest.id.as_str()) || taken_ids.contains(&manifest.id) {
        problems.push(format!(
            "The id {} is already used by the platform; the add-on needs another id.",
            manifest.id
        ));
    }
    for subscription in &manifest.events {
        let from_extension = subscription
            .event
            .split_once('.')
            .is_some_and(|(source, _)| {
                source != manifest.id && installed.iter().any(|id| id == source)
            });
        if !HOST_EVENTS.contains(&subscription.event.as_str()) && !from_extension {
            problems.push(format!(
                "It reacts to {}, which neither the platform nor an installed add-on publishes.",
                subscription.event
            ));
        }
    }
    let mut names = BTreeSet::new();
    for schedule in &manifest.schedules {
        if !names.insert(schedule.name.as_str()) {
            problems.push(format!("The schedule {} is listed twice.", schedule.name));
        }
        if Cron::parse(&schedule.cron).is_none() {
            problems.push(format!(
                "The schedule {} has a time pattern the platform cannot read: {}.",
                schedule.name, schedule.cron
            ));
        }
    }
    problems
}

fn address_problem(base_url: &str) -> Option<String> {
    let (secure, rest) = match base_url.strip_prefix("https://") {
        Some(rest) => (true, rest),
        None => (false, base_url.strip_prefix("http://").unwrap_or(base_url)),
    };
    let authority = rest.split('/').next().unwrap_or(rest);
    let host = authority.split(':').next().unwrap_or(authority);
    let literal = host.parse::<Ipv4Addr>().ok();
    let loopback =
        host.eq_ignore_ascii_case("localhost") || literal.is_some_and(|ip| ip.is_loopback());
    if loopback {
        return None;
    }
    if literal.is_some_and(is_internal) {
        return Some(format!(
            "The add-on address {host} is a private, link-local or shared network address. Run the add-on on this server (127.0.0.1) or give it a public name with https."
        ));
    }
    (!secure).then(|| {
        format!(
            "The add-on address {base_url} uses http. Only an add-on on this server (127.0.0.1 or localhost) may use http; any other needs https."
        )
    })
}

fn is_internal(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || first == 0
        || (first == 100 && (64..128).contains(&second))
}

fn check_items(
    object: &Map<String, Value>,
    name: &str,
    fields: &[Field],
    problems: &mut Vec<String>,
) {
    let Some(value) = object.get(name) else {
        return;
    };
    let Some(items) = value.as_array() else {
        problems.push(format!("Its {name} must be a list."));
        return;
    };
    for (position, item) in items.iter().enumerate() {
        let number = position.saturating_add(1);
        let Some(item) = item.as_object() else {
            problems.push(format!("Entry {number} of {name} is not an object."));
            continue;
        };
        if item
            .keys()
            .any(|key| !fields.iter().any(|field| field.name == key))
        {
            problems.push(format!(
                "Entry {number} of {name} has a field the protocol does not define."
            ));
        }
        for field in fields {
            match item.get(field.name) {
                None => problems.push(format!("Entry {number} of {name} has no {}.", field.name)),
                Some(value) if !(field.check)(value) => problems.push(format!(
                    "Entry {number} of {name} must have a {} that is {}.",
                    field.name, field.rule
                )),
                Some(_) => {}
            }
        }
    }
}

fn text_between(value: &Value, least: usize, most: usize) -> bool {
    value
        .as_str()
        .is_some_and(|text| (least..=most).contains(&text.chars().count()))
}

fn is_permission(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|name| permissions::description(name).is_some())
}

fn is_permission_list(value: &Value) -> bool {
    value.as_array().is_some_and(|items| {
        let distinct: BTreeSet<Option<&str>> = items.iter().map(Value::as_str).collect();
        items.iter().all(is_permission) && distinct.len() == items.len()
    })
}

fn is_lower_word(text: &str, extra: &[u8]) -> bool {
    let mut bytes = text.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && bytes
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || extra.contains(&byte))
}

pub(crate) fn is_event_name(text: &str) -> bool {
    text.split_once('.')
        .is_some_and(|(source, name)| is_lower_word(source, b"") && is_lower_word(name, b"_"))
}

fn is_unreserved(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._~-".contains(&byte))
}

fn is_number(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'))
}

fn is_version(text: &str) -> bool {
    let (core, pre) = text
        .split_once('-')
        .map_or((text, None), |(core, pre)| (core, Some(pre)));
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| is_number(part))
        && pre.is_none_or(|pre| {
            !pre.is_empty()
                && pre
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
        })
}

fn is_base_url(text: &str) -> bool {
    let Some(rest) = text
        .strip_prefix("http://")
        .or_else(|| text.strip_prefix("https://"))
    else {
        return false;
    };
    let (authority, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    let (host, port) = authority
        .split_once(':')
        .map_or((authority, None), |(host, port)| (host, Some(port)));
    let host_valid = !host.is_empty()
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte));
    let port_valid = port.is_none_or(|port| {
        (1..=5).contains(&port.len()) && port.bytes().all(|byte| byte.is_ascii_digit())
    });
    let path_valid = path.is_empty()
        || path
            .strip_prefix('/')
            .is_some_and(|path| path.split('/').all(is_unreserved));
    host_valid && port_valid && path_valid
}

fn is_path(value: &Value) -> bool {
    value.as_str().is_some_and(|path| {
        path.chars().count() <= 200
            && !RESERVED_PATHS.contains(&path)
            && path.strip_prefix('/').is_some_and(|rest| {
                rest.split('/').all(|segment| {
                    is_unreserved(segment)
                        || segment
                            .strip_prefix('{')
                            .and_then(|inner| inner.strip_suffix('}'))
                            .is_some_and(|name| {
                                name.bytes().next().is_some_and(|first| {
                                    first.is_ascii_lowercase() || first == b'_'
                                }) && name.bytes().all(|byte| {
                                    byte.is_ascii_lowercase()
                                        || byte.is_ascii_digit()
                                        || byte == b'_'
                                })
                            })
                })
            })
    })
}

fn is_cron_shape(text: &str) -> bool {
    let fields: Vec<&str> = text.split(' ').collect();
    fields.len() == 5
        && fields.iter().all(|field| {
            !field.is_empty()
                && field
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || b"*,/-".contains(&byte))
        })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{host_problems, read};

    const VECTORS: &str =
        include_str!("../../../spec/plugin-protocol/v1/conformance/manifests.json");

    #[test]
    fn agrees_with_every_manifest_conformance_vector() -> Result<(), serde_json::Error> {
        let vectors: Value = serde_json::from_str(VECTORS)?;
        for case in vectors["cases"].as_array().into_iter().flatten() {
            let accepted = read(&case["manifest"]).is_ok();

            assert_eq!(
                Some(accepted),
                case["valid"].as_bool(),
                "case {} was {}",
                case["name"],
                if accepted { "accepted" } else { "rejected" }
            );
        }
        Ok(())
    }

    #[test]
    fn refuses_a_page_guarded_by_a_permission_the_extension_does_not_request() -> Result<(), String>
    {
        let manifest = read(&json!({
            "protocol": "v1",
            "id": "hello",
            "name": "Hello",
            "version": "1.0.0",
            "base_url": "http://127.0.0.1:8801",
            "permissions": ["shell.navigate"],
            "pages": [{ "path": "/hello", "label": "Hello", "section": "Extensions", "permission": "labs.open" }],
            "events": [{ "event": "booking.cancelled", "path": "/events/cancelled" }],
            "schedules": [{ "name": "digest", "cron": "99 * * * *", "path": "/digest" }]
        }))
        .map_err(|problems| problems.join(" "))?;

        let problems = host_problems(&manifest, &["labs".to_owned()], &[]);

        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems[0].contains("labs.open"));
        assert!(problems[1].contains("booking.cancelled"));
        assert!(problems[2].contains("99 * * * *"));
        Ok(())
    }

    #[test]
    fn refuses_an_id_a_core_plugin_already_uses() -> Result<(), String> {
        let manifest = read(&json!({
            "protocol": "v1",
            "id": "labs",
            "name": "Labs again",
            "version": "1.0.0",
            "base_url": "http://127.0.0.1:8801",
            "permissions": []
        }))
        .map_err(|problems| problems.join(" "))?;

        assert_eq!(host_problems(&manifest, &["labs".to_owned()], &[]).len(), 1);
        Ok(())
    }

    fn at(base_url: &str) -> Result<Vec<String>, String> {
        let manifest = read(&json!({
            "protocol": "v1",
            "id": "hello",
            "name": "Hello",
            "version": "1.0.0",
            "base_url": base_url,
            "permissions": []
        }))
        .map_err(|problems| problems.join(" "))?;
        Ok(host_problems(&manifest, &[], &[]))
    }

    #[test]
    fn refuses_an_add_on_on_a_private_or_link_local_address() -> Result<(), String> {
        for refused in [
            "https://10.0.0.5",
            "https://172.16.4.2:8443",
            "https://192.168.1.10/hello",
            "http://169.254.169.254",
            "https://100.64.0.1",
            "http://0.0.0.0:8801",
        ] {
            let problems = at(refused)?;
            assert_eq!(problems.len(), 1, "{refused}: {problems:?}");
            assert!(problems[0].contains("private"), "{refused}: {problems:?}");
        }
        Ok(())
    }

    #[test]
    fn plain_http_is_only_for_an_add_on_on_this_server() -> Result<(), String> {
        for allowed in [
            "http://127.0.0.1:8801",
            "http://127.0.0.2:8801",
            "http://localhost:8801",
            "https://ext.example.edu/hello",
            "https://203.0.113.7",
        ] {
            assert_eq!(at(allowed)?, Vec::<String>::new(), "{allowed}");
        }
        for refused in ["http://ext.example.edu", "http://203.0.113.7:8801"] {
            let problems = at(refused)?;
            assert_eq!(problems.len(), 1, "{refused}: {problems:?}");
            assert!(
                problems[0].contains("needs https"),
                "{refused}: {problems:?}"
            );
        }
        Ok(())
    }
}
