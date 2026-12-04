const LOSS_WORDS: [&str; 2] = ["loss", "train_loss"];
const STEP_WORDS: [&str; 5] = ["step", "global_step", "iter", "iteration", "steps"];
const REVA_PREFIX: &str = "reva: ";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Progress {
    pub(crate) loss: Option<f64>,
    pub(crate) step: Option<f64>,
}

pub(crate) fn read(log: &str) -> Progress {
    let mut progress = Progress::default();
    for line in log.lines().rev() {
        let words: Vec<String> = line
            .split(|character: char| {
                !(character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-'))
            })
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        for pair in words.windows(2) {
            let value = pair[1]
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite());
            if progress.loss.is_none() && LOSS_WORDS.contains(&pair[0].as_str()) {
                progress.loss = value;
            }
            if progress.step.is_none() && STEP_WORDS.contains(&pair[0].as_str()) {
                progress.step = value.filter(|step| *step >= 0.0);
            }
        }
        if progress.loss.is_some() && progress.step.is_some() {
            break;
        }
    }
    progress
}

pub(crate) fn last_problem(log: &str) -> Option<&str> {
    log.lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix(REVA_PREFIX))
        .filter(|line| !line.starts_with("pinned") && !line.starts_with("training finished"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_latest_loss_and_step_from_common_log_shapes() {
        let log = "reva: pinned to GPU share MIG-1\n\
                   {'loss': 2.5, 'step': 1}\n\
                   Step 40/400 | loss=1.875 | lr 0.0001\n\
                   saving checkpoint\n";
        assert_eq!(
            read(log),
            Progress {
                loss: Some(1.875),
                step: Some(40.0),
            }
        );
        assert_eq!(
            read("iter: 12, train_loss: 0.5\n"),
            Progress {
                loss: Some(0.5),
                step: Some(12.0),
            }
        );
        assert_eq!(read("loading model\n"), Progress::default());
        assert_eq!(
            read("loss nan step 3"),
            Progress {
                loss: None,
                step: Some(3.0)
            }
        );
    }

    #[test]
    fn names_the_studio_reason_a_job_stopped() {
        let log = "reva: pinned to GPU share MIG-1\nreva: the dataset /data/datasets/x is not in the shared datasets folder; copy it there and start the run again\n";
        assert_eq!(
            last_problem(log),
            Some(
                "the dataset /data/datasets/x is not in the shared datasets folder; copy it there and start the run again"
            )
        );
        assert_eq!(last_problem("reva: training finished\n"), None);
        assert_eq!(last_problem("Traceback\n"), None);
    }
}
