use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::{Call, Caller, Error};

/// What a tool gives back.
#[derive(Debug, Clone)]
pub enum Output {
    /// An object, sent as it is and as text, for programs that read only text.
    Json(Value),
    Text(String),
    /// A picture, with a line saying what it shows.
    Png(Vec<u8>, String),
    Parts(Vec<Part>),
}

/// A part of a tool's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Png(Vec<u8>),
    Jpeg(Vec<u8>),
    Wav(Vec<u8>),
}

impl Part {
    /// The parts of an MCP tool result.
    pub fn all_of(result: &Value) -> Vec<Self> {
        let parts = result["content"].as_array().into_iter().flatten();
        parts.filter_map(Self::of).collect()
    }

    fn of(content: &Value) -> Option<Self> {
        if let Some(text) = content["text"].as_str() {
            return Some(Self::Text(text.to_owned()));
        }
        let bytes = STANDARD.decode(content["data"].as_str()?).ok()?;
        match content["mimeType"].as_str()? {
            "image/png" => Some(Self::Png(bytes)),
            "image/jpeg" => Some(Self::Jpeg(bytes)),
            "audio/wav" => Some(Self::Wav(bytes)),
            _ => None,
        }
    }

    fn content(&self) -> Value {
        let data = |kind: &str, media: &str, bytes: &[u8]| json!({ "type": kind, "data": STANDARD.encode(bytes), "mimeType": media });
        match self {
            Self::Text(text) => json!({ "type": "text", "text": text }),
            Self::Png(png) => data("image", "image/png", png),
            Self::Jpeg(jpeg) => data("image", "image/jpeg", jpeg),
            Self::Wav(wav) => data("audio", "audio/wav", wav),
        }
    }
}

impl Output {
    /// The output as an MCP tool result.
    pub fn into_result(self) -> Value {
        let parts = match self {
            Self::Json(value) => {
                return json!({
                    "content": [Part::Text(value.to_string()).content()],
                    "structuredContent": value,
                });
            }
            Self::Text(text) => vec![Part::Text(text)],
            Self::Png(png, note) => vec![Part::Png(png), Part::Text(note)],
            Self::Parts(parts) => parts,
        };
        json!({ "content": parts.iter().map(Part::content).collect::<Vec<_>>() })
    }
}

/// Where a tool's answer goes, at once or later.
#[derive(Debug, Clone)]
pub struct Answer {
    call: Call,
    caller: Arc<Caller>,
}

impl Answer {
    pub fn new(call: Call, caller: Caller) -> Self {
        Self {
            call,
            caller: Arc::new(caller),
        }
    }

    /// Who asked.
    pub fn caller(&self) -> &Caller {
        &self.caller
    }

    pub fn send(&self, result: Result<Output, Error>) {
        self.call.reply(result.map(Output::into_result));
    }

    /// Says what the call waits for.
    pub fn note(&self, message: &str) {
        self.call.note("waiting", json!({ "message": message }));
    }

    /// Says how much of the call is done, from 0 to 1.
    pub fn share(&self, message: &str, share: f64) {
        let share = share.clamp(0.0, 1.0);
        self.call
            .note("waiting", json!({ "message": message, "share": share }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_are_tool_results() {
        let result = Output::Json(json!({ "n": 1 })).into_result();
        assert_eq!(result["structuredContent"]["n"], 1);
        assert_eq!(result["content"][0]["text"], r#"{"n":1}"#);
        let result = Output::Png(vec![1, 2, 3], "a dot".into()).into_result();
        assert_eq!(result["content"][0]["data"], "AQID");
        assert_eq!(result["content"][1]["text"], "a dot");
        let parts = vec![Part::Jpeg(vec![1]), Part::Wav(vec![2])];
        let result = Output::Parts(parts.clone()).into_result();
        assert_eq!(result["content"][0]["mimeType"], "image/jpeg");
        assert_eq!(result["content"][1]["type"], "audio");
        assert_eq!(Part::all_of(&result), parts);
    }
}
