use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const RESTARTED_AT: &str = "kubectl.kubernetes.io/restartedAt";

pub fn cordon() -> Value {
    json!({ "spec": { "unschedulable": true } })
}

pub fn uncordon() -> Value {
    json!({ "spec": { "unschedulable": null } })
}

pub fn label(key: &str, value: Option<&str>) -> Value {
    json!({ "metadata": { "labels": { key: value } } })
}

pub fn replicas(count: u32) -> Value {
    json!({ "spec": { "replicas": count } })
}

pub fn restart(at: OffsetDateTime) -> Value {
    let at = at.format(&Rfc3339).unwrap_or_default();
    json!({ "spec": { "template": { "metadata": { "annotations": { RESTARTED_AT: at } } } } })
}

pub fn merge(target: &mut Value, patch: &Value) {
    let Value::Object(changes) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    if let Value::Object(fields) = target {
        for (key, change) in changes {
            if change.is_null() {
                fields.remove(key);
            } else {
                merge(fields.entry(key.clone()).or_insert(Value::Null), change);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merging_sets_nested_fields_and_removes_nulls() {
        let mut node =
            json!({ "metadata": { "name": "worker-1" }, "spec": { "unschedulable": true } });

        merge(&mut node, &uncordon());
        merge(&mut node, &label("pool", Some("student")));

        assert_eq!(
            node,
            json!({ "metadata": { "name": "worker-1", "labels": { "pool": "student" } }, "spec": {} })
        );
    }

    #[test]
    fn restart_stamps_the_pod_template_with_the_time() -> Result<(), time::error::ComponentRange> {
        let at = OffsetDateTime::from_unix_timestamp(1_796_115_600)?;

        assert_eq!(
            restart(at)["spec"]["template"]["metadata"]["annotations"][RESTARTED_AT],
            "2026-12-01T09:00:00Z"
        );
        Ok(())
    }
}
