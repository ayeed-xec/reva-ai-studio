use std::collections::BTreeSet;

use studio_plugin::{Caller, Catalogue, Reach, Scope};

use super::error::RoleError;
use super::model::RoleScope;

const LONGEST_NAME: usize = 60;

pub(crate) fn role_name(name: &str) -> Result<String, RoleError> {
    let name = name.trim();
    if name.is_empty() {
        Err(RoleError::BlankName)
    } else if name.chars().count() > LONGEST_NAME {
        Err(RoleError::NameTooLong(name.to_owned()))
    } else {
        Ok(name.to_owned())
    }
}

pub(crate) fn permissions(
    catalogue: &Catalogue,
    scope: RoleScope,
    chosen: &[String],
) -> Result<Vec<String>, RoleError> {
    let mut checked = BTreeSet::new();
    for name in chosen {
        let permission = catalogue
            .find(name)
            .ok_or_else(|| RoleError::UnknownPermission(name.clone()))?;
        if scope != RoleScope::Global && !catalogue.is_scopable(permission) {
            return Err(RoleError::NotScopable(name.clone()));
        }
        checked.insert(name.clone());
    }
    Ok(checked.into_iter().collect())
}

pub(crate) fn may_grant(
    caller: &Caller,
    catalogue: &Catalogue,
    permissions: &[String],
    place: Option<Scope>,
) -> bool {
    permissions.iter().all(|name| {
        catalogue.find(name).is_none_or(|permission| match place {
            None => caller.reach(permission) == Some(&Reach::Everywhere),
            Some(scope) => caller.holds_on(permission, scope),
        })
    })
}

#[cfg(test)]
mod tests {
    use studio_plugin::{Permission, UserId};
    use uuid::Uuid;

    use super::*;

    const REVIEW: Permission = Permission::new("grading.review");
    const CONFIGURE: Permission = Permission::new("admin.configure");

    fn catalogue() -> Catalogue {
        Catalogue::new([REVIEW, CONFIGURE], [REVIEW])
    }

    fn names(permissions: &[&str]) -> Vec<String> {
        permissions.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_batch_role_refuses_a_permission_no_plugin_checks_per_batch() {
        let refused = permissions(&catalogue(), RoleScope::Batch, &names(&["admin.configure"]));

        assert!(matches!(refused, Err(RoleError::NotScopable(name)) if name == "admin.configure"));
    }

    #[test]
    fn chosen_permissions_are_sorted_without_repeats() -> Result<(), RoleError> {
        let chosen = names(&["grading.review", "admin.configure", "grading.review"]);

        assert_eq!(
            permissions(&catalogue(), RoleScope::Global, &chosen)?,
            ["admin.configure", "grading.review"]
        );
        Ok(())
    }

    #[test]
    fn a_grant_held_for_one_batch_lets_its_holder_give_it_only_there() {
        let batch = Scope::Batch(Uuid::now_v7());
        let caller = Caller::new(UserId::from_uuid(Uuid::nil()), []).granted_on(REVIEW, batch);
        let review = names(&["grading.review"]);

        assert!(may_grant(&caller, &catalogue(), &review, Some(batch)));
        assert!(!may_grant(
            &caller,
            &catalogue(),
            &review,
            Some(Scope::Batch(Uuid::nil()))
        ));
        assert!(!may_grant(&caller, &catalogue(), &review, None));
    }

    #[test]
    fn names_are_trimmed_and_must_not_be_blank() -> Result<(), RoleError> {
        assert_eq!(role_name("  Lab assistant ")?, "Lab assistant");
        assert!(matches!(role_name("   "), Err(RoleError::BlankName)));
        Ok(())
    }
}
