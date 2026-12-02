use std::error::Error;
use std::fmt::Write;

use serde_json::{Map, Value};

use crate::names::{identifier, snake_case};
use crate::schemas::{Generated, reference};

const METHODS: [&str; 5] = ["get", "put", "post", "patch", "delete"];
const PATH_ITEM_KEYS: [&str; 8] = [
    "summary",
    "description",
    "parameters",
    "get",
    "put",
    "post",
    "patch",
    "delete",
];
const OPERATION_KEYS: [&str; 8] = [
    "operationId",
    "summary",
    "description",
    "tags",
    "parameters",
    "requestBody",
    "responses",
    "security",
];
const PARAMETER_PREFIX: &str = "#/components/parameters/";

#[derive(Clone)]
struct Parameter {
    name: String,
    variable: String,
    in_path: bool,
    required: bool,
    rust: &'static str,
}

struct Operation<'a> {
    method: &'a str,
    path: &'a str,
    body: &'a Value,
    location: String,
}

pub fn render_operations(document: &Value) -> Generated {
    let paths = document
        .get("paths")
        .and_then(Value::as_object)
        .ok_or("the OpenAPI document has no paths")?;
    let library = document
        .pointer("/components/parameters")
        .and_then(Value::as_object);
    let mut code = String::from("impl HostClient {\n");
    for (path, item) in paths {
        let location = format!("paths.{path}");
        unknown_key(item, &PATH_ITEM_KEYS, &location)?;
        let shared = parameters(item, library, &location)?;
        for method in METHODS {
            if let Some(body) = item.get(method) {
                let operation = Operation {
                    method,
                    path,
                    body,
                    location: format!("{location}.{method}"),
                };
                code.push_str(&render_operation(&operation, &shared, library)?);
            }
        }
    }
    code.truncate(code.trim_end().len());
    code.push_str("\n}\n");
    Ok(code)
}

fn unknown_key(value: &Value, known: &[&str], location: &str) -> Result<(), Box<dyn Error>> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{location}: expected a JSON object"))?;
    match object.keys().find(|key| !known.contains(&key.as_str())) {
        Some(key) => {
            Err(format!("{location}: the Rust generator does not support `{key}` here").into())
        }
        None => Ok(()),
    }
}

fn parameters(
    owner: &Value,
    library: Option<&Map<String, Value>>,
    location: &str,
) -> Result<Vec<Parameter>, Box<dyn Error>> {
    let Some(list) = owner.get("parameters") else {
        return Ok(Vec::new());
    };
    list.as_array()
        .ok_or_else(|| format!("{location}.parameters: expected a list"))?
        .iter()
        .map(|entry| {
            let resolved = match entry.get("$ref").and_then(Value::as_str) {
                Some(target) => target
                    .strip_prefix(PARAMETER_PREFIX)
                    .and_then(|name| library?.get(name))
                    .ok_or_else(|| format!("{location}: cannot resolve parameter {target}"))?,
                None => entry,
            };
            parameter(resolved, location)
        })
        .collect()
}

fn parameter(definition: &Value, location: &str) -> Result<Parameter, Box<dyn Error>> {
    let name = definition
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{location}: a parameter has no name"))?;
    let place = definition.get("in").and_then(Value::as_str);
    let in_path = match place {
        Some("path") => true,
        Some("query") => false,
        _ => {
            return Err(
                format!("{location}: parameter {name} must be in the path or the query").into(),
            );
        }
    };
    let required = definition.get("required") == Some(&Value::Bool(true));
    if in_path && !required {
        return Err(format!("{location}: path parameter {name} must be required").into());
    }
    let schema = definition.get("schema").unwrap_or(&Value::Null);
    let rust = match (
        schema.get("type").and_then(Value::as_str),
        schema.get("format").and_then(Value::as_str),
    ) {
        (Some("string"), None) => "&str",
        (Some("string"), Some("uuid")) => "uuid::Uuid",
        (Some("integer"), Some("int32")) => "i32",
        (Some("integer"), Some("int64")) => "i64",
        _ => {
            return Err(format!(
                "{location}: parameter {name} must be a string, a uuid, an int32 or an int64"
            )
            .into());
        }
    };
    Ok(Parameter {
        variable: identifier(name, location)?,
        name: name.to_owned(),
        in_path,
        required,
        rust,
    })
}

fn success(operation: &Operation<'_>) -> Result<Option<String>, Box<dyn Error>> {
    let responses = operation
        .body
        .get("responses")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{}: no responses", operation.location))?;
    let mut successes = responses.iter().filter(|(code, _)| code.starts_with('2'));
    let (Some((code, answer)), None) = (successes.next(), successes.next()) else {
        return Err(format!(
            "{}: exactly one 2xx response is supported",
            operation.location
        )
        .into());
    };
    match answer.get("content") {
        None => Ok(None),
        Some(content) => {
            let location = format!("{}.responses.{code}", operation.location);
            let schema = content
                .pointer("/application~1json/schema")
                .ok_or_else(|| {
                    format!("{location}: only application/json answers are supported")
                })?;
            Ok(Some(reference(schema, &location)?))
        }
    }
}

fn request_body(operation: &Operation<'_>) -> Result<Option<String>, Box<dyn Error>> {
    let Some(body) = operation.body.get("requestBody") else {
        return Ok(None);
    };
    let location = format!("{}.requestBody", operation.location);
    if body.get("required") != Some(&Value::Bool(true)) {
        return Err(format!("{location}: request bodies must be required").into());
    }
    let schema = body
        .pointer("/content/application~1json/schema")
        .ok_or_else(|| format!("{location}: only application/json bodies are supported"))?;
    Ok(Some(reference(schema, &location)?))
}

fn render_operation(
    operation: &Operation<'_>,
    shared: &[Parameter],
    library: Option<&Map<String, Value>>,
) -> Generated {
    let location = &operation.location;
    unknown_key(operation.body, &OPERATION_KEYS, location)?;
    let operation_id = operation
        .body
        .get("operationId")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{location}: every operation needs an operationId"))?;
    let function = identifier(&snake_case(operation_id), location)?;
    let mut all: Vec<Parameter> = parameters(operation.body, library, location)?;
    all.extend(shared.iter().cloned());
    let body = request_body(operation)?;
    let answer = success(operation)?;
    let signed = operation.body.get("security") != Some(&Value::Array(Vec::new()));
    let (segments, conversions) = segments(operation.path, &all, location)?;

    let mut signature = String::new();
    for parameter in all.iter().filter(|parameter| parameter.in_path) {
        write!(signature, ", {}: {}", parameter.variable, parameter.rust)?;
    }
    if let Some(body) = &body {
        write!(signature, ", body: &{body}")?;
    }
    let mut queries = String::new();
    for parameter in all.iter().filter(|parameter| !parameter.in_path) {
        let (variable, name) = (&parameter.variable, &parameter.name);
        if parameter.required {
            write!(signature, ", {variable}: {}", parameter.rust)?;
            writeln!(
                queries,
                "        request = request.query(&[({name:?}, {variable})]);"
            )?;
        } else {
            write!(signature, ", {variable}: Option<{}>", parameter.rust)?;
            writeln!(
                queries,
                "        if let Some({variable}) = {variable} {{\n            request = request.query(&[({name:?}, {variable})]);\n        }}"
            )?;
        }
    }
    let binding = if queries.is_empty() { "let" } else { "let mut" };
    let authorization = if signed {
        ".bearer_auth(&self.installation_token)"
    } else {
        ""
    };
    let payload = if body.is_some() { ".json(body)" } else { "" };
    let (output, reader) = answer.map_or(("()".to_owned(), "read_empty"), |answer| {
        (answer, "read_json")
    });
    Ok(format!(
        "    pub async fn {function}(&self{signature}) -> Result<{output}, HostError> {{\n{conversions}        let url = self.endpoint(&[{segments}])?;\n        {binding} request = self.http.{method}(url){authorization}{payload};\n{queries}        {reader}(request).await\n    }}\n\n",
        method = operation.method,
    ))
}

fn segments(
    path: &str,
    parameters: &[Parameter],
    location: &str,
) -> Result<(String, String), Box<dyn Error>> {
    let mut segments = Vec::new();
    let mut conversions = String::new();
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        match segment
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'))
        {
            Some(name) => {
                let parameter = parameters
                    .iter()
                    .find(|parameter| parameter.in_path && parameter.name == name)
                    .ok_or_else(|| format!("{location}: path parameter {name} is not declared"))?;
                let variable = &parameter.variable;
                if parameter.rust == "&str" {
                    segments.push(variable.clone());
                } else {
                    writeln!(
                        conversions,
                        "        let {variable} = {variable}.to_string();"
                    )?;
                    segments.push(format!("{variable}.as_str()"));
                }
            }
            None => segments.push(format!("{segment:?}")),
        }
    }
    Ok((segments.join(", "), conversions))
}
