use std::fmt;

use super::client::ClusterError;

const LONGEST_NAME: usize = 253;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind {
    group: &'static str,
    version: &'static str,
    plural: &'static str,
    namespaced: bool,
}

impl Kind {
    pub const NODES: Self = Self::core("nodes", false);
    pub const NAMESPACES: Self = Self::core("namespaces", false);
    pub const PERSISTENT_VOLUMES: Self = Self::core("persistentvolumes", false);
    pub const PODS: Self = Self::core("pods", true);
    pub const EVENTS: Self = Self::core("events", true);
    pub const CONFIG_MAPS: Self = Self::core("configmaps", true);
    pub const SECRETS: Self = Self::core("secrets", true);
    pub const SERVICES: Self = Self::core("services", true);
    pub const PERSISTENT_VOLUME_CLAIMS: Self = Self::core("persistentvolumeclaims", true);
    pub const DEPLOYMENTS: Self = Self::custom("apps", "v1", "deployments", true);
    pub const JOBS: Self = Self::custom("batch", "v1", "jobs", true);
    pub const POD_DISRUPTION_BUDGETS: Self =
        Self::custom("policy", "v1", "poddisruptionbudgets", true);
    pub const VLLM_RUNTIMES: Self =
        Self::custom("production-stack.vllm.ai", "v1alpha1", "vllmruntimes", true);
    pub const LONGHORN_VOLUMES: Self = Self::custom("longhorn.io", "v1beta2", "volumes", true);
    pub const LONGHORN_SNAPSHOTS: Self = Self::custom("longhorn.io", "v1beta2", "snapshots", true);

    const fn core(plural: &'static str, namespaced: bool) -> Self {
        Self::custom("", "v1", plural, namespaced)
    }

    pub const fn custom(
        group: &'static str,
        version: &'static str,
        plural: &'static str,
        namespaced: bool,
    ) -> Self {
        Self {
            group,
            version,
            plural,
            namespaced,
        }
    }

    pub fn plural(self) -> &'static str {
        self.plural
    }

    pub fn is_namespaced(self) -> bool {
        self.namespaced
    }

    pub(super) fn path(
        self,
        namespace: Option<&str>,
        name: Option<&str>,
    ) -> Result<String, ClusterError> {
        let mut path = if self.group.is_empty() {
            format!("api/{}", self.version)
        } else {
            format!("apis/{}/{}", self.group, self.version)
        };
        match (self.namespaced, namespace) {
            (true, Some(namespace)) => {
                path.push_str("/namespaces/");
                path.push_str(segment(namespace)?);
            }
            (false, Some(namespace)) => {
                return Err(ClusterError::Invalid(format!(
                    "{self} are not kept in a namespace, so `{namespace}` cannot be used"
                )));
            }
            (true, None) if name.is_some() => {
                return Err(ClusterError::Invalid(format!(
                    "{self} live in a namespace; name the namespace as well"
                )));
            }
            _ => {}
        }
        path.push('/');
        path.push_str(self.plural);
        if let Some(name) = name {
            path.push('/');
            path.push_str(segment(name)?);
        }
        Ok(path)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.plural)
    }
}

pub(crate) fn segment(value: &str) -> Result<&str, ClusterError> {
    let bytes = value.as_bytes();
    let edges_ok = bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric);
    let body_ok = bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-.".contains(byte));
    if edges_ok && body_ok && bytes.len() <= LONGEST_NAME {
        Ok(value)
    } else {
        Err(ClusterError::Invalid(format!(
            "`{value}` is not a valid cluster object name; use lowercase letters, digits, `-` and `.`"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_kinds_live_under_api_v1_and_named_groups_under_apis() -> Result<(), ClusterError> {
        assert_eq!(
            Kind::NODES.path(None, Some("worker-1"))?,
            "api/v1/nodes/worker-1"
        );
        assert_eq!(
            Kind::DEPLOYMENTS.path(Some("reva-inference"), Some("student-router"))?,
            "apis/apps/v1/namespaces/reva-inference/deployments/student-router"
        );
        assert_eq!(
            Kind::VLLM_RUNTIMES.path(Some("reva-inference"), None)?,
            "apis/production-stack.vllm.ai/v1alpha1/namespaces/reva-inference/vllmruntimes"
        );
        assert_eq!(Kind::PODS.path(None, None)?, "api/v1/pods");
        Ok(())
    }

    #[test]
    fn refuses_names_that_would_leave_the_object_path() {
        for name in ["../secrets", "a/b", "Upper", "", "-edge", "trailing."] {
            assert!(Kind::NODES.path(None, Some(name)).is_err(), "{name}");
        }
    }

    #[test]
    fn refuses_a_namespace_for_cluster_kinds_and_a_bare_name_for_namespaced_kinds() {
        assert!(Kind::NODES.path(Some("default"), Some("worker-1")).is_err());
        assert!(Kind::PODS.path(None, Some("router-0")).is_err());
    }
}
