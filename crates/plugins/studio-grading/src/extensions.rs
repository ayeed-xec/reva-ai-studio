pub mod store;

use studio_plugin::{Caller, PluginState, UserId};
use studio_ports::roster::PersonId;
use time::OffsetDateTime;

use crate::GradingPorts;
use crate::domain::{AssignmentId, Duty, Reason, extended_due};
use crate::error::Error;
use crate::service::{class_list, taught};

use self::store::Extension;

pub struct ExtensionRequest<'a> {
    pub assignment: AssignmentId,
    pub student: UserId,
    pub due_at: OffsetDateTime,
    pub reason: &'a str,
}

pub async fn extend(
    state: &PluginState,
    ports: &GradingPorts,
    caller: &Caller,
    request: ExtensionRequest<'_>,
) -> Result<Extension, Error> {
    let assignment = taught(state, caller, Duty::Extend, request.assignment).await?;
    let reason = Reason::for_extension(request.reason)?;
    let due_at = extended_due(request.due_at, assignment.due_at)?;
    let person = PersonId::from_uuid(request.student.as_uuid());
    if !class_list(ports, assignment.batch)
        .await?
        .iter()
        .any(|entry| entry.person == Some(person))
    {
        return Err(Error::NotOnClassList);
    }
    let extension = Extension {
        assignment: assignment.id,
        student: request.student,
        due_at,
        reason: reason.as_str().to_owned(),
        granted_by: caller.user(),
    };
    let mut transaction = state.db.pool().begin().await?;
    store::save(&mut transaction, &extension, state.clock.now()).await?;
    transaction.commit().await?;
    Ok(extension)
}
