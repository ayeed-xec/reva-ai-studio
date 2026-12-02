//! GPU devices as the cluster and its metrics name them.

use crate::value::{InvalidValue, require_dns_subdomain, text_value};

/// The name of a Kubernetes node.
///
/// ```
/// use studio_ports::gpu::NodeName;
///
/// let node = NodeName::new("worker-2")?;
/// assert_eq!(node.to_string(), "worker-2");
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeName(String);

impl NodeName {
    /// Accepts a DNS subdomain, which is what Kubernetes allows for node names.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when `value` is not a DNS subdomain.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        require_dns_subdomain("node name", &value)?;
        Ok(Self(value))
    }
}

text_value!(NodeName);

/// One addressable GPU unit: a whole GPU, or one MIG instance on it.
///
/// ```
/// use studio_ports::gpu::{GpuDevice, NodeName};
///
/// let node = NodeName::new("worker-1")?;
/// let teaching = GpuDevice::whole(node.clone(), 0);
/// let research_slice = GpuDevice::mig(node, 1, 2);
/// assert_ne!(teaching, research_slice);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GpuDevice {
    /// The node the GPU is installed in.
    pub node: NodeName,
    /// The GPU's index on that node, as the driver numbers it.
    pub index: u32,
    /// The MIG GPU instance id, or `None` for the whole GPU.
    pub mig_instance: Option<u32>,
}

impl GpuDevice {
    /// A GPU used whole, without MIG partitions.
    #[must_use]
    pub fn whole(node: NodeName, index: u32) -> Self {
        Self {
            node,
            index,
            mig_instance: None,
        }
    }

    /// One MIG instance on a partitioned GPU.
    #[must_use]
    pub fn mig(node: NodeName, index: u32, instance: u32) -> Self {
        Self {
            node,
            index,
            mig_instance: Some(instance),
        }
    }
}
