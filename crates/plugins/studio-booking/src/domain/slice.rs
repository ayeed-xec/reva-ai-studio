use std::num::NonZeroU16;

use studio_compute::names::ResourceName;
use studio_ports::gpu::{GpuDevice, NodeName};

use super::names::{Pool, SliceId};

pub const BOOKING_LABEL: &str = "studio.reva.edu.in/booking";
pub const USER_LABEL: &str = "studio.reva.edu.in/user";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slice {
    pub id: SliceId,
    pub node: NodeName,
    pub gpu_index: u8,
    pub mig_instance: Option<u8>,
    pub size_gb: NonZeroU16,
    pub pool: Pool,
    pub resource: ResourceName,
    pub purpose: String,
    pub bookable: bool,
}

impl Slice {
    pub fn device(&self) -> GpuDevice {
        let index = u32::from(self.gpu_index);
        match self.mig_instance {
            Some(instance) => GpuDevice::mig(self.node.clone(), index, u32::from(instance)),
            None => GpuDevice::whole(self.node.clone(), index),
        }
    }
}
