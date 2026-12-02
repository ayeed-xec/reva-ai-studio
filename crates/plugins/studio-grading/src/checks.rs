use std::num::NonZeroU32;

const CHECK: &str = "def check_";
const QUOTES: [&str; 4] = ["\"\"\"", "'''", "\"", "'"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredCheck {
    pub name: String,
    pub points: u32,
    pub hint: Option<String>,
}

pub fn declared(source: &str) -> Vec<DeclaredCheck> {
    std::iter::once(0)
        .chain(source.match_indices('\n').map(|(at, _)| at + 1))
        .filter_map(|start| source.get(start..)?.strip_prefix(CHECK))
        .filter_map(declared_check)
        .collect()
}

pub fn points_possible(checks: &[DeclaredCheck]) -> NonZeroU32 {
    checks
        .iter()
        .try_fold(0_u32, |sum, check| sum.checked_add(check.points))
        .and_then(NonZeroU32::new)
        .unwrap_or(NonZeroU32::MIN)
}

fn declared_check(rest: &str) -> Option<DeclaredCheck> {
    let (name, rest) = rest.split_once('(')?;
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let close = closing_parenthesis(rest)?;
    let parameters = rest.get(..close)?;
    let body = rest.get(close..)?.split_once(':')?.1;
    Some(DeclaredCheck {
        name: name.to_owned(),
        points: declared_points(parameters),
        hint: docstring(body),
    })
}

fn closing_parenthesis(text: &str) -> Option<usize> {
    let mut depth = 0_u32;
    for (at, character) in text.char_indices() {
        match character {
            '(' | '[' | '{' => depth = depth.saturating_add(1),
            ')' if depth == 0 => return Some(at),
            ')' | ']' | '}' => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    None
}

fn declared_points(parameters: &str) -> u32 {
    for parameter in parameters.split(',').map(str::trim) {
        if parameter.starts_with('*') {
            break;
        }
        let Some(after) = parameter.strip_prefix("points") else {
            continue;
        };
        match after.split_once('=') {
            Some((annotation, default))
                if annotation.trim().is_empty() || annotation.trim_start().starts_with(':') =>
            {
                return default.trim().parse().unwrap_or(1);
            }
            _ => {}
        }
    }
    1
}

fn docstring(body: &str) -> Option<String> {
    let body = body.trim_start();
    let body = body.strip_prefix(['r', 'R']).unwrap_or(body);
    let quote = QUOTES.into_iter().find(|quote| body.starts_with(quote))?;
    let (text, _) = body.get(quote.len()..)?.split_once(quote)?;
    let hint = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!hint.is_empty()).then_some(hint)
}

#[cfg(test)]
mod tests {
    use super::{DeclaredCheck, declared, points_possible};

    const CHECKS: &str = r#"import numpy as np

def check_loads_the_data():
    assert len(rows) == 150

def check_tokenizer_output(points=2):
    """Split on whitespace before counting
    tokens; punctuation stays attached."""
    tokens = student.call("tokenize", "a b")
    assert len(tokens) == 12, f"expected 12 tokens, got {len(tokens)}"

def check_macro_f1(points: int = 3) -> None:
    'Compare with the baseline in cell 2.'
    assert f1 > 0.78

def helper(points=9):
    pass

    def check_nested(points=5):
        pass

def check_keyword_only(*, points=4):
    pass
"#;

    #[test]
    fn reads_names_points_and_hints_like_the_grading_driver() {
        let found = declared(CHECKS);

        assert_eq!(
            found,
            [
                DeclaredCheck {
                    name: "loads_the_data".to_owned(),
                    points: 1,
                    hint: None
                },
                DeclaredCheck {
                    name: "tokenizer_output".to_owned(),
                    points: 2,
                    hint: Some(
                        "Split on whitespace before counting tokens; punctuation stays attached."
                            .to_owned()
                    )
                },
                DeclaredCheck {
                    name: "macro_f1".to_owned(),
                    points: 3,
                    hint: Some("Compare with the baseline in cell 2.".to_owned())
                },
                DeclaredCheck {
                    name: "keyword_only".to_owned(),
                    points: 1,
                    hint: None
                },
            ]
        );
        assert_eq!(points_possible(&found).get(), 7);
    }

    #[test]
    fn points_that_are_not_whole_numbers_count_as_one() {
        let found =
            declared("def check_a(points=-2):\n    pass\ndef check_b(points=2.5):\n    pass\n");

        assert_eq!(found.iter().map(|check| check.points).sum::<u32>(), 2);
    }

    #[test]
    fn a_file_without_checks_is_worth_one_point() {
        assert_eq!(points_possible(&declared("print('hello')\n")).get(), 1);
    }
}
