use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rig_core::completion::message::{
    AssistantContent, Audio, AudioMediaType, DocumentSourceKind, Image, ImageMediaType, Message,
    ToolResultContent, UserContent,
};

use super::ToolResult;
use crate::Part;

/// Where the person said something, rather than a tool.
pub fn turn_starts(history: &[Message]) -> Vec<usize> {
    (0..history.len())
        .filter(|&index| {
            matches!(&history[index], Message::User { content }
                if !content.iter().any(|part| matches!(part, UserContent::ToolResult(_))))
        })
        .collect()
}

/// Leaves out long results and pictures from before the last `keep` turns, and says whether there were any.
pub fn shorten_old_results(history: &mut [Message], keep: usize) -> bool {
    let starts = turn_starts(history);
    let Some(&boundary) = starts
        .len()
        .checked_sub(keep)
        .and_then(|first| starts.get(first))
    else {
        return false;
    };
    let mut shortened = false;
    for message in &mut history[..boundary] {
        let Message::User { content } = message else {
            continue;
        };
        for part in content.iter_mut() {
            match part {
                UserContent::ToolResult(result) if long(&result.content) => {
                    result.content = vec![ToolResultContent::text(format!(
                        "(This {} result was left out to make room; call the tool again if \
                         it is needed.)",
                        result.name
                    ))];
                    shortened = true;
                }
                UserContent::Image(_) => {
                    *part = UserContent::text("(A picture, left out to make room.)");
                    shortened = true;
                }
                UserContent::Audio(_) => {
                    *part = UserContent::text("(A sound, left out to make room.)");
                    shortened = true;
                }
                _ => {}
            }
        }
    }
    shortened
}

/// In bytes. Shorter results, such as ids and counts, stay.
const OLD_RESULT_LIMIT: usize = 600;

fn long(content: &[ToolResultContent]) -> bool {
    let mut length = 0;
    for part in content {
        match part {
            ToolResultContent::Text(text) => length += text.text().len(),
            ToolResultContent::Image(_) => return true,
            other => length += serde_json::to_string(other).map_or(0, |json| json.len()),
        }
    }
    length > OLD_RESULT_LIMIT
}

/// The part as a picture, if it is one.
pub fn picture(part: &Part) -> Option<Image> {
    let (bytes, media_type) = match part {
        Part::Png(png) => (png, ImageMediaType::PNG),
        Part::Jpeg(jpeg) => (jpeg, ImageMediaType::JPEG),
        Part::Text(_) | Part::Wav(_) => return None,
    };
    Some(Image {
        data: DocumentSourceKind::Base64(STANDARD.encode(bytes)),
        media_type: Some(media_type),
        detail: None,
        additional_params: None,
    })
}

pub fn sound(wav: &[u8]) -> Audio {
    Audio {
        data: DocumentSourceKind::Base64(STANDARD.encode(wav)),
        media_type: Some(AudioMediaType::WAV),
        additional_params: None,
    }
}

pub fn tool_content(result: ToolResult, vision: bool) -> Vec<ToolResultContent> {
    let mut content: Vec<ToolResultContent> = result
        .content
        .into_iter()
        .map(|part| match part {
            Part::Text(text) => ToolResultContent::text(text),
            Part::Wav(_) => {
                ToolResultContent::text("(A sound, left out: this model cannot hear sound.)")
            }
            Part::Png(_) | Part::Jpeg(_) if !vision => {
                ToolResultContent::text("(A picture, left out: this model cannot see pictures.)")
            }
            part => {
                picture(&part).map_or_else(|| ToolResultContent::text(""), ToolResultContent::Image)
            }
        })
        .collect();
    if content.is_empty() {
        content.push(ToolResultContent::text(if result.failed {
            "The tool failed."
        } else {
            "Done."
        }));
    }
    content
}

pub fn text_of(content: &[AssistantContent]) -> String {
    content
        .iter()
        .filter_map(|part| match part {
            AssistantContent::Text(text) => Some(text.text()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_long_results_are_left_out() {
        let result = |text: &str| {
            UserContent::tool_result(
                rig_core::completion::message::LocalCallId::new().into(),
                "page_text".try_into().expect("a tool name"),
                vec![ToolResultContent::text(text)],
            )
        };
        let long_text = "word ".repeat(200);
        let mut history = vec![
            Message::user("What is on page 3?"),
            Message::User {
                content: vec![result(&long_text), result("Done.")],
            },
            Message::user("And page 4?"),
            Message::User {
                content: vec![result(&long_text)],
            },
        ];
        assert_eq!(turn_starts(&history), vec![0, 2]);
        let whole = format!("{history:?}");
        assert!(!shorten_old_results(&mut history, 2));
        assert_eq!(format!("{history:?}"), whole);
        assert!(shorten_old_results(&mut history, 1));
        let texts: Vec<String> = history
            .iter()
            .flat_map(|message| match message {
                Message::User { content } => content
                    .iter()
                    .filter_map(|part| match part {
                        UserContent::ToolResult(result) => match &result.content[0] {
                            ToolResultContent::Text(text) => Some(text.text().to_owned()),
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect();
        assert!(texts[0].starts_with("(This page_text result was left out"));
        assert_eq!(texts[1], "Done.");
        assert_eq!(texts[2], long_text);
        assert!(!shorten_old_results(&mut history, 1));
    }

    #[test]
    fn tool_results_keep_text_and_pictures() {
        let result = ToolResult {
            id: "a".to_owned(),
            content: vec![Part::Text("hi".to_owned()), Part::Png(vec![1, 2, 3])],
            failed: false,
        };
        let content = tool_content(result.clone(), true);
        assert_eq!(content.len(), 2);
        assert!(matches!(&content[1], ToolResultContent::Image(_)));
        let jpeg = ToolResult {
            content: vec![Part::Jpeg(vec![1]), Part::Wav(vec![2])],
            ..result.clone()
        };
        let content = tool_content(jpeg, true);
        assert!(matches!(&content[0], ToolResultContent::Image(image)
            if image.media_type == Some(ImageMediaType::JPEG)));
        assert!(matches!(&content[1], ToolResultContent::Text(_)));
        let content = tool_content(result, false);
        assert_eq!(content.len(), 2);
        assert!(!matches!(&content[1], ToolResultContent::Image(_)));
        let failed = ToolResult {
            id: "b".to_owned(),
            content: Vec::new(),
            failed: true,
        };
        assert_eq!(tool_content(failed, true).len(), 1);
    }
}
