use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub protocol: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub base_url: String,
    pub permissions: Vec<String>,
    #[serde(default)]
    pub pages: Vec<Page>,
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub events: Vec<Subscription>,
    #[serde(default)]
    pub schedules: Vec<Schedule>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub path: String,
    pub label: String,
    pub section: String,
    pub permission: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub method: String,
    pub path: String,
    pub permission: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    pub event: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub name: String,
    pub cron: String,
    pub path: String,
}

impl Manifest {
    pub fn permission_for(&self, method: &str, path: &str) -> Option<&str> {
        let pages = self
            .pages
            .iter()
            .filter(|_| method == "GET")
            .map(|page| (page.path.as_str(), page.permission.as_str()));
        self.routes
            .iter()
            .filter(|route| route.method == method)
            .map(|route| (route.path.as_str(), route.permission.as_str()))
            .chain(pages)
            .find(|(template, _)| path_matches(template, path))
            .map(|(_, permission)| permission)
    }
}

pub fn path_matches(template: &str, path: &str) -> bool {
    let mut expected = template.split('/');
    let mut actual = path.split('/');
    loop {
        match (expected.next(), actual.next()) {
            (None, None) => return true,
            (Some(part), Some(segment)) if is_parameter(part) && !segment.is_empty() => {}
            (Some(part), Some(segment)) if part == segment => {}
            _ => return false,
        }
    }
}

fn is_parameter(part: &str) -> bool {
    part.len() > 2 && part.starts_with('{') && part.ends_with('}')
}
