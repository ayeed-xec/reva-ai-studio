use studio_ports::value::{InvalidValue, require_dns_label, require_dns_subdomain};

macro_rules! text_value {
    ($name:ident) => {
        impl $name {
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Namespace(String);

impl Namespace {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        require_dns_label("namespace", &value)?;
        Ok(Self(value))
    }
}

text_value!(Namespace);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkloadName(String);

impl WorkloadName {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        require_dns_label("workload name", &value)?;
        Ok(Self(value))
    }
}

text_value!(WorkloadName);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClaimName(String);

impl ClaimName {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        require_dns_subdomain("volume claim name", &value)?;
        Ok(Self(value))
    }
}

text_value!(ClaimName);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceName(String);

impl ResourceName {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        require_qualified_name("resource name", &value)?;
        Ok(Self(value))
    }
}

text_value!(ResourceName);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LabelKey(String);

impl LabelKey {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        require_qualified_name("label key", &value)?;
        Ok(Self(value))
    }
}

text_value!(LabelKey);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LabelValue(String);

impl LabelValue {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        if value.is_empty() || is_name_part(&value) {
            Ok(Self(value))
        } else {
            Err(InvalidValue::new("label value", value, NAME_PART_RULE))
        }
    }
}

text_value!(LabelValue);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageRef(String);

impl ImageRef {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        if value.is_empty() || value.contains(char::is_whitespace) {
            Err(InvalidValue::new(
                "container image",
                value,
                "it must be a non-empty reference without spaces",
            ))
        } else {
            Ok(Self(value))
        }
    }
}

text_value!(ImageRef);

const NAME_PART_RULE: &str = "it must be at most 63 letters, digits, '-', '_' or '.', starting and ending with a letter or digit";

fn require_qualified_name(kind: &'static str, value: &str) -> Result<(), InvalidValue> {
    let name = match value.split_once('/') {
        Some((prefix, name)) => {
            require_dns_subdomain(kind, prefix)?;
            name
        }
        None => value,
    };
    if is_name_part(name) {
        Ok(())
    } else {
        Err(InvalidValue::new(kind, value, NAME_PART_RULE))
    }
}

fn is_name_part(value: &str) -> bool {
    let edge = |byte: Option<u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric());
    value.len() <= 63
        && edge(value.bytes().next())
        && edge(value.bytes().last())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}
