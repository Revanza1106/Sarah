use crate::llm::types::Message;

pub fn estimate_tokens(msg: &Message) -> usize {
    let mut chars = msg.content.chars().count();
    if let Some(calls) = &msg.tool_calls {
        for call in calls {
            chars += call.function.name.len();
            chars += call.function.arguments.to_string().chars().count();
        }
    }
    chars / 4 + 8
}

pub fn trim(messages: Vec<Message>, budget: usize) -> Vec<Message> {
    let mut system: Vec<Message> = Vec::new();
    let mut rest: Vec<Message> = Vec::new();
    for m in messages {
        if m.role == "system" {
            system.push(m);
        } else {
            rest.push(m);
        }
    }

    let mut blocks: Vec<Vec<Message>> = Vec::new();
    for m in rest {
        let is_tool_result = m.role == "tool";
        let prev_opens_block = blocks
            .last()
            .and_then(|b| b.last())
            .map(|p| p.role == "assistant" && p.tool_calls.is_some() || p.role == "tool")
            .unwrap_or(false);

        if is_tool_result && prev_opens_block {
            blocks.last_mut().expect("blok ada").push(m);
        } else {
            blocks.push(vec![m]);
        }
    }

    let used: usize = system.iter().map(estimate_tokens).sum();
    let mut remaining = budget.saturating_sub(used);

    let mut kept: Vec<Vec<Message>> = Vec::new();
    for block in blocks.into_iter().rev() {
        let cost: usize = block.iter().map(estimate_tokens).sum();
        if cost > remaining {
            break;
        }
        remaining -= cost;
        kept.push(block);
    }
    kept.reverse();

    let mut out = system;
    for block in kept {
        out.extend(block);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::{FunctionCall, ToolCall};
    use serde_json::json;

    fn call_block() -> Vec<Message> {
        vec![
            Message::assistant_tool_calls(
                String::new(),
                vec![ToolCall {
                    id: Some("c1".into()),
                    function: FunctionCall {
                        name: "list_devices".into(),
                        arguments: json!({ "status": "offline" }),
                        index: None,
                    },
                }],
            ),
            Message::tool_result("list_devices", "[]"),
        ]
    }

    #[test]
    fn system_prompt_selalu_dipertahankan() {
        let msgs = vec![
            Message::system("kamu asisten CMS"),
            Message::user("x".repeat(10_000)),
        ];
        let out = trim(msgs, 100);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].role, "system");
    }

    #[test]
    fn tool_call_tidak_terpisah_dari_hasilnya() {
        let mut msgs = vec![Message::system("sistem"), Message::user("pesan lama")];
        msgs.extend(call_block());
        msgs.push(Message::user("pesan baru"));

        let out = trim(msgs, 200);
        let has_call = out.iter().any(|m| m.tool_calls.is_some());
        let has_result = out.iter().any(|m| m.role == "tool");
        assert_eq!(has_call, has_result);
    }

    #[test]
    fn pesan_terbaru_diprioritaskan() {
        let msgs = vec![
            Message::system("s"),
            Message::user("a".repeat(400)),
            Message::user("pesan terakhir"),
        ];
        let out = trim(msgs, 120);
        assert_eq!(out.last().unwrap().content, "pesan terakhir");
    }
}
