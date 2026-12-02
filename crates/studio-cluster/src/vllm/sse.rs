#[derive(Debug, Default)]
pub(super) struct EventDecoder {
    pending: Vec<u8>,
    data: Vec<String>,
}

impl EventDecoder {
    pub(super) fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.pending.extend_from_slice(bytes);
        let mut events = Vec::new();
        while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
            let raw: Vec<u8> = self.pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&raw);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    events.push(self.data.join("\n"));
                    self.data.clear();
                }
            } else if let Some(value) = line.strip_prefix("data:") {
                self.data
                    .push(value.strip_prefix(' ').unwrap_or(value).to_owned());
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yields_an_event_only_once_its_blank_line_arrives() {
        let mut decoder = EventDecoder::default();

        assert_eq!(decoder.push(b"data: {\"a\":1}\n"), Vec::<String>::new());
        assert_eq!(decoder.push(b"\n"), ["{\"a\":1}"]);
    }

    #[test]
    fn joins_bytes_split_inside_a_line_and_inside_a_character() {
        let mut decoder = EventDecoder::default();
        let text = "data: caf\u{e9}\n\n".as_bytes();
        let (first, second) = text.split_at(10);

        assert_eq!(decoder.push(first), Vec::<String>::new());
        assert_eq!(decoder.push(second), ["caf\u{e9}"]);
    }

    #[test]
    fn reads_carriage_return_line_ends_and_several_events_per_chunk() {
        let mut decoder = EventDecoder::default();

        assert_eq!(
            decoder.push(b"data: one\r\n\r\ndata: two\r\n\r\n"),
            ["one", "two"]
        );
    }

    #[test]
    fn joins_multi_line_data_and_skips_comments_and_other_fields() {
        let mut decoder = EventDecoder::default();

        assert_eq!(
            decoder.push(b": keep-alive\n\nevent: message\nid: 7\ndata: first\ndata:second\n\n"),
            ["first\nsecond"]
        );
    }
}
