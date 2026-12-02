use std::error::Error;
use std::fmt::Write;

use serde_json::{Map, Value};

use crate::names::{identifier, pascal_case};

const KNOWN_KEYWORDS: [&str; 14] = [
    "$ref",
    "additionalProperties",
    "description",
    "enum",
    "format",
    "items",
    "maxLength",
    "maximum",
    "minLength",
    "minimum",
    "pattern",
    "properties",
    "required",
    "type",
];
const REFERENCE_PREFIX: &str = "#/components/schemas/";

pub type Generated = Result<String, Box<dyn Error>>;

struct FieldType {
    rust: String,
    with: Option<&'static str>,
}

pub fn render_schemas(schemas: &Map<String, Value>) -> Generated {
    let mut code = String::new();
    for (name, schema) in schemas {
        code.push_str(&render_struct(name, schema)?);
    }
    Ok(code)
}

pub fn reference(schema: &Value, location: &str) -> Generated {
    schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|target| target.strip_prefix(REFERENCE_PREFIX))
        .map(str::to_owned)
        .ok_or_else(|| {
            format!("{location}: only a $ref to {REFERENCE_PREFIX}<name> is supported here").into()
        })
}

fn checked(schema: &Value, location: &str) -> Result<(), Box<dyn Error>> {
    let object = schema
        .as_object()
        .ok_or_else(|| format!("{location}: a schema must be a JSON object"))?;
    match object
        .keys()
        .find(|keyword| !KNOWN_KEYWORDS.contains(&keyword.as_str()))
    {
        Some(keyword) => Err(format!(
            "{location}: the Rust generator does not support the `{keyword}` keyword"
        )
        .into()),
        None => Ok(()),
    }
}

fn render_struct(name: &str, schema: &Value) -> Generated {
    let location = format!("components.schemas.{name}");
    if !name.starts_with(|c: char| c.is_ascii_uppercase())
        || !name.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Err(format!("{location}: schema names must be PascalCase").into());
    }
    checked(schema, &location)?;
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .filter(|properties| !properties.is_empty())
        .ok_or_else(|| format!("{location}: only objects with named properties are supported"))?;
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut enums = String::new();
    let mut fields = String::new();
    for (property, property_schema) in properties {
        let field_location = format!("{location}.properties.{property}");
        let field = identifier(property, &field_location)?;
        let mut field_type =
            field_type(name, property, property_schema, &mut enums, &field_location)?;
        if required.contains(&property.as_str()) {
            if let Some(with) = field_type.with {
                writeln!(fields, "    #[serde(with = {with:?})]")?;
            }
        } else {
            match field_type.with {
                Some(with) => writeln!(
                    fields,
                    "    #[serde(default, skip_serializing_if = \"Option::is_none\", with = \"{with}::option\")]"
                )?,
                None => writeln!(
                    fields,
                    "    #[serde(default, skip_serializing_if = \"Option::is_none\")]"
                )?,
            }
            field_type.rust = format!("Option<{}>", field_type.rust);
        }
        writeln!(fields, "    pub {field}: {},", field_type.rust)?;
    }
    Ok(format!(
        "{enums}#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]\npub struct {name} {{\n{fields}}}\n\n"
    ))
}

fn field_type(
    owner: &str,
    property: &str,
    schema: &Value,
    enums: &mut String,
    location: &str,
) -> Result<FieldType, Box<dyn Error>> {
    checked(schema, location)?;
    let plain = |rust: &str| FieldType {
        rust: rust.to_owned(),
        with: None,
    };
    if schema.get("$ref").is_some() {
        return Ok(plain(&reference(schema, location)?));
    }
    let format = schema.get("format").and_then(Value::as_str);
    match schema.get("type").and_then(Value::as_str) {
        None if schema.get("type").is_none() => Ok(plain("serde_json::Value")),
        Some("string") if schema.get("enum").is_some() => {
            let name = format!("{owner}{}", pascal_case(property));
            enums.push_str(&render_enum(&name, schema, location)?);
            Ok(plain(&name))
        }
        Some("string") => match format {
            None => Ok(plain("String")),
            Some("uuid") => Ok(plain("uuid::Uuid")),
            Some("date-time") => Ok(FieldType {
                rust: "time::OffsetDateTime".to_owned(),
                with: Some("time::serde::rfc3339"),
            }),
            Some(other) => Err(format!("{location}: string format `{other}` is not supported").into()),
        },
        Some("integer") => match format {
            Some("int32") => Ok(plain("i32")),
            Some("int64") => Ok(plain("i64")),
            _ => Err(format!("{location}: integers need format int32 or int64").into()),
        },
        Some("number") => Ok(plain("f64")),
        Some("boolean") => Ok(plain("bool")),
        Some("array") => {
            let items = schema
                .get("items")
                .ok_or_else(|| format!("{location}: an array needs items"))?;
            let item = field_type(owner, property, items, enums, &format!("{location}.items"))?;
            if item.with.is_some() {
                return Err(format!("{location}: arrays of date-time are not supported").into());
            }
            Ok(plain(&format!("Vec<{}>", item.rust)))
        }
        Some("object")
            if schema.get("properties").is_none()
                && schema.get("additionalProperties") == Some(&Value::Bool(true)) =>
        {
            Ok(plain("serde_json::Map<String, serde_json::Value>"))
        }
        _ => Err(format!(
            "{location}: only string, integer, number, boolean, array, free-form object and $ref properties are supported"
        )
        .into()),
    }
}

fn render_enum(name: &str, schema: &Value, location: &str) -> Generated {
    let values = schema
        .get("enum")
        .and_then(Value::as_array)
        .filter(|values| !values.is_empty())
        .ok_or_else(|| format!("{location}: enum must be a non-empty list"))?;
    let mut variants = String::new();
    for value in values {
        let text = value
            .as_str()
            .ok_or_else(|| format!("{location}: only string enums are supported"))?;
        let variant = pascal_case(text);
        if !variant.starts_with(|c: char| c.is_ascii_uppercase()) {
            return Err(
                format!("{location}: enum value `{text}` cannot name a Rust variant").into(),
            );
        }
        writeln!(variants, "    #[serde(rename = {text:?})]\n    {variant},")?;
    }
    Ok(format!(
        "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]\npub enum {name} {{\n{variants}}}\n\n"
    ))
}
