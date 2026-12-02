use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use futures::stream::{self, BoxStream, StreamExt};
use tokio::sync::mpsc;

use super::frames::Frames;

const REPLY: &str = "A GPU runs thousands of small threads at once, which suits the matrix arithmetic that neural networks spend most of their time on.";

pub type FrameStream = BoxStream<'static, io::Result<Vec<u8>>>;

pub fn scripted(
    frames: &Frames,
    pace: Duration,
    prompt_tokens: u32,
    max_tokens: usize,
) -> FrameStream {
    let words: Vec<String> = REPLY.split(' ').map(|word| format!(" {word}")).collect();
    let tokens: Vec<Vec<u8>> = words
        .iter()
        .take(max_tokens)
        .map(|word| frames.token(word))
        .collect();
    let reason = if words.len() > max_tokens {
        "length"
    } else {
        "stop"
    };
    let sent = u32::try_from(tokens.len()).unwrap_or(u32::MAX);
    let all: Vec<Vec<u8>> = frames
        .opening()
        .into_iter()
        .chain(tokens)
        .chain(frames.closing(reason, prompt_tokens, sent))
        .collect();
    stream::iter(all)
        .then(move |frame| async move {
            tokio::time::sleep(pace).await;
            Ok(frame)
        })
        .boxed()
}

pub fn first_token(frames: &Frames) -> FrameStream {
    let first: Vec<Vec<u8>> = frames
        .opening()
        .into_iter()
        .chain([frames.token("A")])
        .collect();
    stream::iter(first).map(Ok).boxed()
}

pub fn released(
    frames: Frames,
    receiver: mpsc::UnboundedReceiver<String>,
    prompt_tokens: u32,
) -> FrameStream {
    let sent = Arc::new(AtomicU32::new(0));
    let counted = Arc::clone(&sent);
    let token_frames = frames.clone();
    let opening = frames.opening();
    let tokens = stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|text| (text, receiver))
    })
    .map(move |text| {
        counted.fetch_add(1, Ordering::SeqCst);
        Ok(token_frames.token(&text))
    });
    let closing =
        stream::once(
            async move { frames.closing("stop", prompt_tokens, sent.load(Ordering::SeqCst)) },
        )
        .flat_map(|closing| stream::iter(closing).map(Ok));
    stream::iter(opening)
        .map(Ok)
        .chain(tokens)
        .chain(closing)
        .boxed()
}

pub fn replay(recorded: &'static str) -> FrameStream {
    let pieces: Vec<Vec<u8>> = recorded.as_bytes().chunks(7).map(<[u8]>::to_vec).collect();
    stream::iter(pieces).map(Ok).boxed()
}
