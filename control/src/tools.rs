use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{Answer, Error, code};

type Run<App, Next> = Box<dyn Fn(&mut App, Value, &Answer) -> Option<Next> + Send + Sync>;

/// A tool of the app `App`. `Kind` is the app's own, for what a tool does, and `Next` what running one gives the app.
pub struct Tool<App, Kind, Next> {
    pub name: &'static str,
    pub title: &'static str,
    pub kind: Kind,
    pub description: &'static str,
    schema: fn() -> Value,
    run: Run<App, Next>,
}

/// What a tool does, as MCP tells it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hints {
    pub reads_only: bool,
    /// What it does can't be undone.
    pub is_final: bool,
    /// It reaches past the app, as printing does.
    pub reaches_out: bool,
}

impl<App: 'static, Kind, Next: 'static> Tool<App, Kind, Next> {
    /// A tool that takes an `Input`. The description is for the model that calls it.
    pub fn new<Input: DeserializeOwned + JsonSchema + 'static>(
        name: &'static str,
        title: &'static str,
        kind: Kind,
        description: &'static str,
        run: fn(&mut App, Input, &Answer) -> Next,
    ) -> Self {
        Self {
            name,
            title,
            kind,
            description,
            schema: schema::<Input>,
            run: Box::new(move |app, arguments, answer| {
                match serde_json::from_value::<Input>(arguments) {
                    Ok(input) => Some(run(app, input, answer)),
                    Err(error) => {
                        let message = format!("{name}: {error}");
                        answer.send(Err(Error::new(code::INVALID_PARAMS, message)));
                        None
                    }
                }
            }),
        }
    }

    /// Runs the tool, which answers through `answer`; `None` when the arguments were wrong.
    pub fn start(&self, app: &mut App, arguments: Value, answer: &Answer) -> Option<Next> {
        (self.run)(app, arguments, answer)
    }

    /// The tool as MCP lists it. `asks` names the app when it asks the person before the tool runs.
    pub fn listed(&self, hints: Hints, asks: Option<&str>) -> Value {
        let mut description = self.description.to_owned();
        if let Some(app) = asks {
            description += &format!(
                " {app} asks the user to allow it first, in the window it acts on, so the call \
                 waits for their answer: tell them to look at {app}."
            );
        }
        json!({
            "name": self.name,
            "title": self.title,
            "description": description,
            "inputSchema": (self.schema)(),
            "annotations": hints.annotations(),
        })
    }
}

impl Hints {
    fn annotations(self) -> Value {
        let mut hints = json!({ "readOnlyHint": self.reads_only });
        if !self.reads_only {
            hints["destructiveHint"] = self.is_final.into();
        }
        if self.reaches_out {
            hints["openWorldHint"] = true.into();
        }
        hints
    }
}

fn schema<Input: JsonSchema>() -> Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(Input)).unwrap_or_default();
    let mut shared = Value::Null;
    if let Some(schema) = schema.as_object_mut() {
        shared = schema.remove("$defs").unwrap_or_default();
        for key in ["$schema", "title", "description", "additionalProperties"] {
            schema.remove(key);
        }
        // Some clients need it even when it is empty.
        schema.entry("properties").or_insert_with(|| json!({}));
    }
    tidy(&mut schema, &shared);
    schema
}

/// Leaves out what only a validator needs, as every model reads the schemas on every turn.
fn tidy(value: &mut Value, shared: &Value) {
    let object = match value {
        Value::Object(object) => object,
        Value::Array(values) => return values.iter_mut().for_each(|value| tidy(value, shared)),
        _ => return,
    };
    if let Some(Value::Array(any)) = object.get("anyOf")
        && any.len() == 2
        && any.iter().any(|one| one["type"] == "null")
        && let Some(Value::Object(other)) = any.iter().find(|one| one["type"] != "null").cloned()
    {
        object.remove("anyOf");
        for (key, value) in other {
            object.entry(key).or_insert(value);
        }
    }
    if let Some(Value::Object(named)) = object
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|name| name.strip_prefix("#/$defs/"))
        .and_then(|name| shared.get(name).cloned())
    {
        object.remove("$ref");
        for (key, value) in named {
            object.entry(key).or_insert(value);
        }
    }
    if let Some(Value::Array(types)) = object.get("type")
        && types.len() == 2
        && let Some(only) = types.iter().find(|one| *one != "null").cloned()
    {
        object.insert("type".into(), only);
    }
    if object.get("format").is_some_and(Value::is_string)
        && let Some(Value::String(format)) = object.remove("format")
        && let Some(bits) = format.strip_prefix("uint")
    {
        if object.get("minimum") == Some(&json!(0)) {
            object.remove("minimum");
        }
        let largest = bits.parse().ok().and_then(|bits| 1_u64.checked_shl(bits));
        if largest.is_some_and(|largest| object.get("maximum") == Some(&json!(largest - 1))) {
            object.remove("maximum");
        }
    }
    if let Some(Value::String(description)) = object.get_mut("description") {
        *description = description.replace('\n', " ");
    }
    for (key, value) in object.iter_mut() {
        match (key.as_str(), value) {
            ("enum" | "required" | "default" | "const" | "examples", _) => {}
            ("properties", Value::Object(fields)) => {
                fields.values_mut().for_each(|field| tidy(field, shared));
            }
            (_, value) => tidy(value, shared),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;
    use crate::{Call, Caller};

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    #[allow(dead_code)]
    struct Input {
        /// The window's number,
        /// the one in front if left out.
        window: Option<u64>,
        level: u8,
        few: Few,
        near: Option<Side>,
        /// A field may have the name of a keyword.
        format: String,
        maximum: Option<i32>,
    }

    #[derive(Deserialize, JsonSchema)]
    struct Few {
        #[schemars(range(max = 9))]
        count: u16,
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(rename_all = "kebab-case")]
    #[allow(dead_code)]
    enum Side {
        Left,
        Right,
    }

    #[derive(Deserialize, JsonSchema)]
    struct Nothing {}

    #[test]
    fn schemas_say_only_what_a_model_needs() {
        let schema = schema::<Input>();
        assert_eq!(
            schema,
            json!({
                "type": "object",
                "properties": {
                    "window": {
                        "type": "integer",
                        "description": "The window's number, the one in front if left out.",
                    },
                    "level": { "type": "integer" },
                    "few": {
                        "type": "object",
                        "properties": { "count": { "type": "integer", "maximum": 9 } },
                        "required": ["count"],
                    },
                    "near": { "type": "string", "enum": ["left", "right"] },
                    "format": {
                        "type": "string",
                        "description": "A field may have the name of a keyword.",
                    },
                    "maximum": { "type": "integer" },
                },
                "required": ["level", "few", "format"],
            })
        );
        assert_eq!(super::schema::<Nothing>()["properties"], json!({}));
    }

    #[test]
    fn a_tool_runs_or_says_what_is_wrong_with_its_input() {
        let tool: Tool<u32, (), &str> = Tool::new(
            "set_level",
            "Set the level",
            (),
            "Sets it.",
            |app, few: Few, answer| {
                *app = few.count.into();
                answer.send(Ok(crate::Output::Text("Set.".into())));
                "next"
            },
        );
        let run = |app: &mut u32, arguments| {
            let (call, pending) = Call::new("tools/call", Value::Null);
            let next = tool.start(app, arguments, &Answer::new(call, Caller::default()));
            (next, pending.wait(&mut |_| {}))
        };
        let mut app = 0;
        assert_eq!(run(&mut app, json!({ "count": 7 })).0, Some("next"));
        assert_eq!(app, 7);
        let (next, outcome) = run(&mut app, json!({ "count": "many" }));
        assert_eq!(next, None);
        assert_eq!(outcome.unwrap_err().code, code::INVALID_PARAMS);
        let listed = tool.listed(Hints::default(), Some("sample"));
        assert_eq!(listed["annotations"]["destructiveHint"], false);
        assert!(
            listed["description"]
                .as_str()
                .unwrap()
                .contains("look at sample")
        );
    }
}
