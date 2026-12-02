#[derive(Debug, PartialEq, Eq)]
pub struct Event {
    pub name: Option<String>,
    pub data: String,
}

#[derive(Default)]
pub struct EventStream {
    pending: Vec<u8>,
}

impl EventStream {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Event> {
        self.pending.extend_from_slice(chunk);
        let mut events = Vec::new();
        while let Some((end, separator)) = frame_end(&self.pending) {
            let frame: Vec<u8> = self.pending.drain(..end + separator).collect();
            if let Some(event) = frame.get(..end).and_then(parse) {
                events.push(event);
            }
        }
        events
    }
}

fn frame_end(buffer: &[u8]) -> Option<(usize, usize)> {
    [&b"\r\n\r\n"[..], &b"\n\n"[..]]
        .into_iter()
        .filter_map(|separator| {
            buffer
                .windows(separator.len())
                .position(|window| window == separator)
                .map(|end| (end, separator.len()))
        })
        .min()
}

fn parse(frame: &[u8]) -> Option<Event> {
    let text = String::from_utf8_lossy(frame);
    let mut name = None;
    let mut data: Vec<&str> = Vec::new();
    for line in text.lines() {
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => name = Some(value.to_owned()),
            "data" => data.push(value),
            _ => {}
        }
    }
    (!data.is_empty()).then(|| Event {
        name,
        data: data.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::{Event, EventStream};

    fn named(name: &str, data: &str) -> Event {
        Event {
            name: Some(name.to_owned()),
            data: data.to_owned(),
        }
    }

    fn unnamed(data: &str) -> Event {
        Event {
            name: None,
            data: data.to_owned(),
        }
    }

    #[test]
    fn reads_named_events_split_across_chunks() {
        let mut stream = EventStream::default();

        let first = stream.push(b"event: token\ndata: {\"text\":\"A\"}\n\nevent: to");
        let second = stream.push(b"ken\ndata: {\"text\":\" tensor\"}\n\n");

        assert_eq!(first, [named("token", "{\"text\":\"A\"}")]);
        assert_eq!(second, [named("token", "{\"text\":\" tensor\"}")]);
    }

    #[test]
    fn skips_keep_alive_comments() {
        let mut stream = EventStream::default();

        let events = stream.push(b":\n\nevent: done\ndata: {}\n\n");

        assert_eq!(events, [named("done", "{}")]);
    }

    #[test]
    fn reads_unnamed_data_lines_with_crlf_endings() {
        let mut stream = EventStream::default();

        let events = stream.push(b"data: {\"a\":1}\r\n\r\ndata: [DONE]\r\n\r\n");

        assert_eq!(events, [unnamed("{\"a\":1}"), unnamed("[DONE]")]);
    }

    #[test]
    fn keeps_a_multibyte_character_split_between_chunks() {
        let mut stream = EventStream::default();
        let text = "data: é\n\n".as_bytes();
        let (head, tail) = text.split_at(7);

        let mut events = stream.push(head);
        events.extend(stream.push(tail));

        assert_eq!(events, [unnamed("é")]);
    }
}
