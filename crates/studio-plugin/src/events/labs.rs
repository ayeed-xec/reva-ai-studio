use uuid::Uuid;

use crate::Event;

/// A lab was published to a class.
///
/// Installed extensions that subscribe to `labs.published` receive it as a webhook with
/// `{"lab_id": ..., "title": ...}` as its data.
///
/// ```
/// use studio_plugin::Event;
/// use studio_plugin::events::LabPublished;
/// use uuid::Uuid;
///
/// let event = LabPublished {
///     lab_id: Uuid::nil(),
///     title: "Tokenisers".to_owned(),
/// };
///
/// assert_eq!(LabPublished::NAME, "labs.published");
/// assert_eq!(event.title, "Tokenisers");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabPublished {
    /// The lab that was published.
    pub lab_id: Uuid,
    /// The lab's title.
    pub title: String,
}

impl Event for LabPublished {
    const NAME: &'static str = "labs.published";
}
