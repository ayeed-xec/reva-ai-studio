use studio_plugin::Permission;

pub(crate) const PEOPLE_LIST_USERS: &str = "people.list_users";

const CATALOGUE: [(&str, &str); 29] = [
    ("admin.configure", "Change the platform's settings"),
    (
        "admin.view_audit",
        "Read the record of who did what on the platform",
    ),
    (
        "booking.book_researcher_slice",
        "Book GPU time for research on a person's behalf",
    ),
    (
        "booking.book_student_slice",
        "Book GPU time for coursework on a person's behalf",
    ),
    (
        "booking.manage",
        "Manage everyone's GPU bookings and the booking calendar",
    ),
    ("booking.queue_job", "Queue research jobs to run on GPUs"),
    ("chat.use", "Chat with the AI models"),
    ("finetune.run", "Start fine-tuning runs"),
    ("finetune.run_research", "Start research fine-tuning runs"),
    (
        "gateway.configure",
        "Change model limits and priorities for classes",
    ),
    ("gateway.use", "Send prompts to the AI models"),
    ("grading.release", "Release grades to students"),
    ("grading.review", "See and review students' submissions"),
    ("grading.submit", "Submit work for grading"),
    ("labs.author", "Write and edit labs"),
    ("labs.open", "Open the labs a person is assigned"),
    ("labs.publish", "Publish labs to classes"),
    ("monitoring.acknowledge", "Acknowledge platform alerts"),
    ("monitoring.view", "See GPU and platform health"),
    (
        "notifications.configure",
        "Change how the platform sends email and Teams messages",
    ),
    (
        "notifications.set_preferences",
        "Change a person's notification choices",
    ),
    ("people.approve_request", "Approve requests for GPU time"),
    (
        "people.endorse_request",
        "Endorse students' requests for GPU time",
    ),
    (
        "people.list_users",
        "See people's names and email addresses",
    ),
    (
        "people.manage_cohorts",
        "Create classes and change who is in them",
    ),
    ("people.request_compute", "Ask for GPU time"),
    (
        "people.view_own_cohorts",
        "See the classes a person teaches",
    ),
    ("releases.view", "Read the platform's release notes"),
    ("shell.navigate", "Show pages to everyone who is signed in"),
];

pub(crate) fn permission(name: &str) -> Option<Permission> {
    CATALOGUE
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(known, _)| Permission::new(known))
}

pub(crate) fn description(name: &str) -> Option<&'static str> {
    CATALOGUE
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, description)| *description)
}

#[cfg(test)]
mod tests {
    use super::{CATALOGUE, permission};

    const SCHEMA: &str = include_str!("../../../spec/plugin-protocol/v1/manifest.schema.json");

    #[test]
    fn describes_exactly_the_permissions_the_protocol_lets_an_extension_request()
    -> Result<(), serde_json::Error> {
        let schema: serde_json::Value = serde_json::from_str(SCHEMA)?;
        let listed: Vec<&str> = schema["$defs"]["permission"]["enum"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .collect();
        let described: Vec<&str> = CATALOGUE.iter().map(|(name, _)| *name).collect();

        assert_eq!(described, listed);
        assert_eq!(permission("sample.read"), None);
        Ok(())
    }
}
