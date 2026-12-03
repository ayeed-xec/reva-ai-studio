use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PolicyOption {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PolicyKind {
    Flag {
        default: bool,
    },
    Choice {
        options: &'static [PolicyOption],
        default: &'static str,
    },
    Number {
        min: i64,
        max: i64,
        default: i64,
        unit: &'static str,
    },
    Batches,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PolicyField {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    #[serde(flatten)]
    pub kind: PolicyKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchRule {
    pub all: bool,
    #[serde(default)]
    pub batches: BTreeSet<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PolicyError(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Persona {
    Admin,
    Faculty,
    Researcher,
    Student,
}

impl Persona {
    pub fn of(roles: &[String]) -> Self {
        let held = |key: &str| roles.iter().any(|role| role.eq_ignore_ascii_case(key));
        if held("admin") {
            Self::Admin
        } else if held("faculty") {
            Self::Faculty
        } else if held("researcher") {
            Self::Researcher
        } else {
            Self::Student
        }
    }
}

impl BatchRule {
    pub fn everyone() -> Self {
        Self {
            all: true,
            batches: BTreeSet::new(),
        }
    }

    pub fn allows(&self, batch: Uuid) -> bool {
        self.all || self.batches.contains(&batch)
    }

    pub fn allows_any(&self, batches: impl IntoIterator<Item = Uuid>) -> bool {
        self.all
            || batches
                .into_iter()
                .any(|batch| self.batches.contains(&batch))
    }
}

impl PolicyField {
    pub const fn flag(
        key: &'static str,
        label: &'static str,
        help: &'static str,
        default: bool,
    ) -> Self {
        Self {
            key,
            label,
            help,
            kind: PolicyKind::Flag { default },
        }
    }

    pub const fn choice(
        key: &'static str,
        label: &'static str,
        help: &'static str,
        options: &'static [PolicyOption],
        default: &'static str,
    ) -> Self {
        Self {
            key,
            label,
            help,
            kind: PolicyKind::Choice { options, default },
        }
    }

    pub const fn number(
        key: &'static str,
        label: &'static str,
        help: &'static str,
        range: (i64, i64),
        default: i64,
        unit: &'static str,
    ) -> Self {
        Self {
            key,
            label,
            help,
            kind: PolicyKind::Number {
                min: range.0,
                max: range.1,
                default,
                unit,
            },
        }
    }

    pub const fn batches(key: &'static str, label: &'static str, help: &'static str) -> Self {
        Self {
            key,
            label,
            help,
            kind: PolicyKind::Batches,
        }
    }

    pub fn default_value(&self) -> Value {
        match self.kind {
            PolicyKind::Flag { default } => Value::Bool(default),
            PolicyKind::Choice { default, .. } => Value::String(default.to_owned()),
            PolicyKind::Number { default, .. } => Value::from(default),
            PolicyKind::Batches => batch_value(&BatchRule::everyone()),
        }
    }

    pub fn defect(&self) -> Option<String> {
        match self.kind {
            PolicyKind::Choice { options, default } => {
                (!options.iter().any(|option| option.value == default))
                    .then(|| format!("its default {default:?} is not one of its options"))
            }
            PolicyKind::Number {
                min, max, default, ..
            } => (min > max || default < min || default > max)
                .then(|| format!("its default {default} is outside {min} to {max}")),
            PolicyKind::Flag { .. } | PolicyKind::Batches => None,
        }
    }

    pub fn check(&self, value: &Value) -> Result<Value, PolicyError> {
        let refuse = |what: String| Err(PolicyError(format!("{}: {what}", self.label)));
        match self.kind {
            PolicyKind::Flag { .. } => match value {
                Value::Bool(_) => Ok(value.clone()),
                _ => refuse("choose on or off.".to_owned()),
            },
            PolicyKind::Choice { options, .. } => match value.as_str() {
                Some(chosen) if options.iter().any(|option| option.value == chosen) => {
                    Ok(value.clone())
                }
                _ => refuse("choose one of the listed options.".to_owned()),
            },
            PolicyKind::Number { min, max, unit, .. } => match value.as_i64() {
                Some(number) if (min..=max).contains(&number) => Ok(Value::from(number)),
                _ => refuse(format!("enter a whole number from {min} to {max} {unit}.")),
            },
            PolicyKind::Batches => match serde_json::from_value::<BatchRule>(value.clone()) {
                Ok(rule) if rule.all => Ok(batch_value(&BatchRule::everyone())),
                Ok(rule) if rule.batches.is_empty() => {
                    refuse("choose at least one batch, or allow every batch.".to_owned())
                }
                Ok(rule) => Ok(batch_value(&rule)),
                Err(_) => refuse("choose every batch or a list of batches.".to_owned()),
            },
        }
    }
}

fn batch_value(rule: &BatchRule) -> Value {
    serde_json::to_value(rule).unwrap_or(Value::Null)
}

#[derive(Clone, Debug, Default)]
struct Book {
    off: BTreeSet<String>,
    values: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default)]
pub struct Features(Arc<RwLock<Arc<Book>>>);

#[derive(Clone, Debug)]
pub struct Policy(Arc<Book>);

impl Features {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_on(&self, plugin: &str) -> bool {
        !self.snapshot().off.contains(plugin)
    }

    pub fn owner_is_on(&self, name: &str) -> bool {
        self.is_on(name.split('.').next().unwrap_or(name))
    }

    pub fn policy(&self) -> Policy {
        Policy(self.snapshot())
    }

    pub fn switch(&self, plugin: &str, on: bool) {
        self.change(|book| {
            if on {
                book.off.remove(plugin);
            } else {
                book.off.insert(plugin.to_owned());
            }
        });
    }

    pub fn set(&self, field: &PolicyField, value: &Value) -> Result<(), PolicyError> {
        let value = field.check(value)?;
        self.change(|book| {
            book.values.insert(field.key.to_owned(), value);
        });
        Ok(())
    }

    fn snapshot(&self) -> Arc<Book> {
        Arc::clone(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn change(&self, edit: impl FnOnce(&mut Book)) {
        let mut guard = self.0.write().unwrap_or_else(PoisonError::into_inner);
        let mut book = Book::clone(&guard);
        edit(&mut book);
        *guard = Arc::new(book);
    }
}

impl Policy {
    pub fn value(&self, field: &PolicyField) -> Value {
        self.0
            .values
            .get(field.key)
            .cloned()
            .unwrap_or_else(|| field.default_value())
    }

    pub fn flag(&self, field: &PolicyField) -> bool {
        match field.kind {
            PolicyKind::Flag { default } => self
                .0
                .values
                .get(field.key)
                .and_then(Value::as_bool)
                .unwrap_or(default),
            _ => false,
        }
    }

    pub fn choice(&self, field: &PolicyField) -> &str {
        match field.kind {
            PolicyKind::Choice { default, .. } => self
                .0
                .values
                .get(field.key)
                .and_then(Value::as_str)
                .unwrap_or(default),
            _ => "",
        }
    }

    pub fn number(&self, field: &PolicyField) -> i64 {
        match field.kind {
            PolicyKind::Number { default, .. } => self
                .0
                .values
                .get(field.key)
                .and_then(Value::as_i64)
                .unwrap_or(default),
            _ => 0,
        }
    }

    pub fn batches(&self, field: &PolicyField) -> BatchRule {
        self.0
            .values
            .get(field.key)
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_else(BatchRule::everyone)
    }
}
