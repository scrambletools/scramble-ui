use rig_core::error::ProviderError;
use serde_json::Value;

/// Why a model did not answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The conversation and the tools no longer fit.
    ContextTooSmall,
    /// The provider turned the key down.
    Key,
    /// With what the provider said, which often names the limit and the wait.
    RateLimited(String),
    NoCredit,
    NoSuchModel,
    /// The provider's servers are busy or failing.
    Unavailable,
    Unreachable,
    /// The model declined to answer.
    Refused,
    /// As the provider put it.
    Other(String),
}

impl Problem {
    pub(super) fn of(error: &ProviderError) -> Problem {
        let response = match error {
            ProviderError::Http(_) => return Problem::Unreachable,
            ProviderError::InvalidAuthentication(_) => return Problem::Key,
            ProviderError::ProviderResponse(response) => response,
            other => return Problem::Other(other.to_string()),
        };
        let body = response.body.to_lowercase();
        if body.contains("context") && (body.contains("exceed") || body.contains("length"))
            || body.contains("prompt is too long")
            || body.contains("too many tokens")
        {
            return Problem::ContextTooSmall;
        }
        if response.refusal {
            return Problem::Refused;
        }
        if body.contains("insufficient_quota")
            || body.contains("credit balance")
            || body.contains("billing")
            || response.status.is_some_and(|status| status.as_u16() == 402)
        {
            return Problem::NoCredit;
        }
        match response.status.map(|status| status.as_u16()) {
            Some(401 | 403) => Problem::Key,
            Some(429) => Problem::RateLimited(provider_message(&response.body)),
            Some(404) => Problem::NoSuchModel,
            Some(500..=599) => Problem::Unavailable,
            _ => Problem::Other(provider_message(&response.body)),
        }
    }
}

fn provider_message(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return body.trim().to_owned();
    };
    let message = [
        &value["error"]["message"],
        &value["error"],
        &value["message"],
        &value["detail"],
    ]
    .into_iter()
    .find_map(|field| field.as_str());
    match message {
        // Some servers put a JSON body in the message again.
        Some(message) if message.trim_start().starts_with('{') => provider_message(message),
        Some(message) => message.trim().to_owned(),
        None => body.trim().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_errors_become_plain_problems() {
        use http::StatusCode;
        use rig_core::ProviderResponseError;
        let reply = |status: u16, body: &str| {
            Problem::of(&ProviderError::ProviderResponse(
                ProviderResponseError::new(StatusCode::from_u16(status).unwrap(), body),
            ))
        };
        let ollama = r#"{"error":"{\"error\":{\"code\":400,\"message\":\"request (9177 tokens) exceeds the available context size (4096 tokens), try increasing it\",\"type\":\"exceed_context_size_error\"}}"}"#;
        assert_eq!(reply(400, ollama), Problem::ContextTooSmall);
        assert_eq!(
            reply(
                400,
                r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 210000 tokens > 200000 maximum"}}"#
            ),
            Problem::ContextTooSmall
        );
        assert_eq!(reply(401, "{}"), Problem::Key);
        let limited = r#"{"error":{"message":"Rate limit reached for gpt-6.1-sol on requests per min (RPM): Limit 3, Used 3. Please try again in 20s.","type":"requests","code":"rate_limit_exceeded"}}"#;
        assert_eq!(
            reply(429, limited),
            Problem::RateLimited(
                "Rate limit reached for gpt-6.1-sol on requests per min (RPM): Limit 3, Used 3. \
                 Please try again in 20s."
                    .to_owned()
            )
        );
        let quota = r#"{"error":{"message":"You exceeded your current quota, please check your plan and billing details.","type":"insufficient_quota","code":"insufficient_quota"}}"#;
        assert_eq!(reply(429, quota), Problem::NoCredit);
        let anthropic = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API."}}"#;
        assert_eq!(reply(400, anthropic), Problem::NoCredit);
        assert_eq!(
            reply(404, r#"{"error":"model 'qwen9' not found"}"#),
            Problem::NoSuchModel
        );
        assert_eq!(reply(529, "{}"), Problem::Unavailable);
        assert_eq!(
            reply(400, r#"{"error":{"message":"Bad tool schema"}}"#),
            Problem::Other("Bad tool schema".to_owned())
        );
        assert_eq!(
            reply(400, r#"{"error":"{\"error\":{\"message\":\"Nested\"}}"}"#),
            Problem::Other("Nested".to_owned())
        );
        assert_eq!(
            reply(400, "plain words"),
            Problem::Other("plain words".to_owned())
        );
    }
}
