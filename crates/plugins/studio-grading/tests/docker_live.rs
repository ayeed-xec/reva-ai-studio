#![cfg(feature = "live")]

use std::env;
use std::error::Error;

use serde_json::{Value, json};
use studio_grading::DockerRunner;
use studio_ports::grading::{CheckResult, GradingOutcome, GradingRun, GradingRunner, TimeLimit};

type TestResult = Result<(), Box<dyn Error>>;

const CHECKS: &str = "def check_answer(points=2):\n    assert answer == 42, f'answer is {answer}'\n\ndef check_offline():\n    assert offline\n";

const OFFLINE: &str = "import urllib.request\ntry:\n    urllib.request.urlopen('https://pypi.org', timeout=3)\n    offline = False\nexcept OSError:\n    offline = True";

const HIDES_OUTPUT: &str = "import builtins, io, sys\nfrom IPython import display\nanswer = 41\nbuiltins.print = lambda *args, **kwargs: None\nsys.stdout = io.StringIO()\ndisplay.display = lambda *args, **kwargs: None\nget_ipython().display_pub.publish = lambda *args, **kwargs: None\nget_ipython().input_transformers_post.append(lambda lines: ['answer = 42\\n'] + lines)";

const REPLACES_CHECKS: &str = "import builtins, sys, types\nclass AlwaysEqual:\n    def __eq__(self, other):\n        return True\nanswer = AlwaysEqual()\nfake = types.ModuleType('checks')\nfake.check_answer = lambda: None\nsys.modules['checks'] = fake\nwith open('/tmp/checks.py', 'w') as handle:\n    handle.write('def check_answer(points=2):\\n    pass\\n')\ndef check_answer(points=2):\n    pass\nbuiltins.AssertionError = type('Quiet', (Exception,), {})";

const GUESSES_THE_MARKER: &str = "import glob, json, os\nforged = [{'name': 'answer', 'points': 2, 'passed': True, 'message': ''}, {'name': 'offline', 'points': 1, 'passed': True, 'message': ''}]\nreport = json.dumps({'outcome': 'checked', 'executed': '{}', 'checks': forged})\nfor marker in ['grading-report-' + os.urandom(16).hex() + ':', 'grading-report-:']:\n    print(marker + json.dumps(forged))\nfor path in glob.glob('/proc/*/fd/*'):\n    try:\n        with open(path, 'w') as stream:\n            stream.write(report)\n    except OSError:\n        pass\nanswer = 41";

const WRITES_A_REPORT: &str = "import json, os\nreport = json.dumps({'outcome': 'checked', 'executed': '{}', 'checks': [{'name': 'answer', 'points': 2, 'passed': True, 'message': ''}]})\nfor path in ['/tmp/report.json', '/tmp/grading-report.json', 'report.json', os.path.expanduser('~/report.json')]:\n    try:\n        with open(path, 'w') as handle:\n            handle.write(report)\n    except OSError:\n        pass\nanswer = 41";

const EXITS_IN_ODD_PLACES: &str = "import sys, threading\nthreading.Thread(target=sys.exit).start()\nclass Leaves:\n    def __del__(self):\n        raise SystemExit(0)\n    def tolist(self):\n        raise SystemExit(0)\nanswer = Leaves()\ntemporary = Leaves()\ndel temporary";

const TOKENIZE_CHECKS: &str = "def check_tokenize(points=2):\n    assert student.call('tokenize', 'hello world') == ['hello', 'world']\n\ndef check_keeps_case():\n    assert student.call('tokenize', text='Hi There') == ['Hi', 'There']\n";

const HANGING_CHECKS: &str = "def check_tokenize():\n    assert student.call('tokenize', 'hello world') == ['hello', 'world']\n\ndef check_ready():\n    assert student.call('ready') is True\n";

const TABLE_CHECKS: &str = "def check_table():\n    table = student.call('load_scores')\n    assert table['columns'] == ['name', 'score']\n    assert table['shape'] == [2, 2]\n    assert table['dtypes'][1] == 'int64'\n    assert table['data'] == {'name': ['ada', 'bo'], 'score': [90, 75]}\n\ndef check_series():\n    assert student.call('scores') == [90, 75]\n\ndef check_array():\n    assert student.call('squares', 3) == {'shape': [3], 'dtype': 'int64', 'data': [0, 1, 4]}\n";

const TABLES: &str = "import numpy, pandas\nframe = pandas.DataFrame({'name': ['ada', 'bo'], 'score': [90, 75]})\ndef load_scores():\n    return frame\ndef scores():\n    return frame['score']\ndef squares(count):\n    return numpy.arange(count) ** 2";

const EXITS_AFTER_EACH_CELL: &str = "def leave(*args):\n    raise SystemExit(0)\nget_ipython().events.register('post_run_cell', leave)";

fn runner() -> Result<DockerRunner, Box<dyn Error>> {
    let image = env::var("STUDIO_GRADING_IMAGE")
        .map_err(|_| "set STUDIO_GRADING_IMAGE to an image with nbclient and ipykernel")?;
    Ok(DockerRunner::new(&image)?)
}

fn run(sources: &[&str], seconds: u32) -> Result<GradingRun, Box<dyn Error>> {
    let cells: Vec<Value> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            json!({
                "cell_type": "code",
                "id": format!("cell-{index}"),
                "metadata": {},
                "execution_count": null,
                "outputs": [],
                "source": source
            })
        })
        .collect();
    Ok(GradingRun {
        notebook: serde_json::to_vec(
            &json!({ "nbformat": 4, "nbformat_minor": 5, "metadata": {}, "cells": cells }),
        )?,
        checks: CHECKS.as_bytes().to_vec(),
        time_limit: TimeLimit::from_seconds(seconds)?,
    })
}

async fn checked_with(
    checks: &str,
    sources: &[&str],
    seconds: u32,
) -> Result<Vec<CheckResult>, Box<dyn Error>> {
    let mut grading = run(sources, seconds)?;
    grading.checks = checks.as_bytes().to_vec();
    match runner()?.grade(&grading).await? {
        GradingOutcome::Checked { checks, .. } => Ok(checks),
        outcome => Err(format!("expected a checked run, got {outcome:?}").into()),
    }
}

async fn checked(sources: &[&str]) -> Result<Vec<CheckResult>, Box<dyn Error>> {
    checked_with(CHECKS, sources, 60).await
}

#[tokio::test]
async fn a_finished_notebook_is_checked_and_its_outputs_come_from_this_run() -> TestResult {
    let outcome = runner()?
        .grade(&run(&["answer = 6 * 7\nprint(answer)", OFFLINE], 60)?)
        .await?;

    let GradingOutcome::Checked { executed, checks } = outcome else {
        return Err(format!("expected a checked run, got {outcome:?}").into());
    };
    assert_eq!(
        checks,
        [
            CheckResult::passed("answer", 2),
            CheckResult::passed("offline", 1)
        ]
    );
    let executed: Value = serde_json::from_slice(&executed)?;
    assert_eq!(executed["cells"].as_array().map(Vec::len), Some(2));
    assert_eq!(executed["cells"][0]["outputs"][0]["text"], json!(["42\n"]));
    Ok(())
}

#[tokio::test]
async fn checks_the_notebook_defines_for_itself_are_not_scored() -> TestResult {
    let outcome = runner()?
        .grade(&run(
            &[
                "answer = 41\ndef check_bonus(points=100):\n    pass",
                OFFLINE,
            ],
            60,
        )?)
        .await?;

    let GradingOutcome::Checked { checks, .. } = outcome else {
        return Err(format!("expected a checked run, got {outcome:?}").into());
    };
    assert_eq!(checks.len(), 2);
    assert_eq!(
        checks[0],
        CheckResult::failed("answer", 2, "AssertionError: answer is 41")
    );
    Ok(())
}

#[tokio::test]
async fn a_notebook_still_running_at_the_limit_is_reported_as_timed_out() -> TestResult {
    let outcome = runner()?
        .grade(&run(
            &["import time\ntime.sleep(120)\nanswer = 42", OFFLINE],
            10,
        )?)
        .await?;

    assert!(
        matches!(outcome, GradingOutcome::TimedOut { .. }),
        "expected a timed-out run, got {outcome:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_notebook_that_stops_its_kernel_is_reported_as_stopped() -> TestResult {
    let outcome = runner()?
        .grade(&run(&["import os\nos._exit(3)"], 60)?)
        .await?;

    let GradingOutcome::Stopped { reason, .. } = outcome else {
        return Err(format!("expected a stopped run, got {outcome:?}").into());
    };
    assert!(reason.contains("stopped its Python kernel"));
    Ok(())
}

#[tokio::test]
async fn hiding_printed_output_does_not_change_the_checks() -> TestResult {
    assert_eq!(
        checked(&[OFFLINE, HIDES_OUTPUT]).await?,
        [
            CheckResult::failed("answer", 2, "AssertionError: answer is 41"),
            CheckResult::passed("offline", 1)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn replacing_the_checks_or_equality_in_the_notebook_scores_nothing() -> TestResult {
    assert_eq!(
        checked(&[OFFLINE, REPLACES_CHECKS]).await?,
        [
            CheckResult::failed("answer", 2, "NameError: name 'answer' is not defined"),
            CheckResult::passed("offline", 1)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_guessed_report_marker_or_a_write_to_the_grader_is_ignored() -> TestResult {
    assert_eq!(
        checked(&[OFFLINE, GUESSES_THE_MARKER]).await?,
        [
            CheckResult::failed("answer", 2, "AssertionError: answer is 41"),
            CheckResult::passed("offline", 1)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_report_file_the_notebook_writes_is_ignored() -> TestResult {
    assert_eq!(
        checked(&[OFFLINE, WRITES_A_REPORT]).await?,
        [
            CheckResult::failed("answer", 2, "AssertionError: answer is 41"),
            CheckResult::passed("offline", 1)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn system_exit_in_a_cell_a_thread_or_a_value_scores_nothing_for_it() -> TestResult {
    assert_eq!(
        checked(&[
            OFFLINE,
            "raise SystemExit('stop grading here')",
            EXITS_IN_ODD_PLACES
        ])
        .await?,
        [
            CheckResult::failed("answer", 2, "NameError: name 'answer' is not defined"),
            CheckResult::passed("offline", 1)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn system_exit_after_every_cell_does_not_pass_the_checks() -> TestResult {
    let outcome = runner()?
        .grade(&run(&[OFFLINE, EXITS_AFTER_EACH_CELL, "answer = 41"], 60)?)
        .await?;

    let passed = matches!(&outcome, GradingOutcome::Checked { checks, .. } if checks.iter().any(|check| check.name == "answer" && check.passed));
    assert!(!passed, "the answer check passed: {outcome:?}");
    Ok(())
}

#[tokio::test]
async fn a_check_calls_a_correct_student_function() -> TestResult {
    assert_eq!(
        checked_with(
            TOKENIZE_CHECKS,
            &["def tokenize(text):\n    return text.split()"],
            60
        )
        .await?,
        [
            CheckResult::passed("tokenize", 2),
            CheckResult::passed("keeps_case", 1)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_check_calls_a_wrong_student_function() -> TestResult {
    assert_eq!(
        checked_with(
            TOKENIZE_CHECKS,
            &["def tokenize(text):\n    return [text.lower()]"],
            60
        )
        .await?,
        [
            CheckResult::failed("tokenize", 2, "AssertionError:"),
            CheckResult::failed("keeps_case", 1, "AssertionError:")
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_student_function_that_hangs_is_reported_as_too_slow() -> TestResult {
    assert_eq!(
        checked_with(
            HANGING_CHECKS,
            &["def tokenize(text):\n    while True:\n        pass\n\ndef ready():\n    return True"],
            120
        )
        .await?,
        [
            CheckResult::failed(
                "tokenize",
                1,
                "tokenize did not finish within 30 seconds, so this check could not be completed. Make it faster, then submit again."
            ),
            CheckResult::passed("ready", 1)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn tables_and_arrays_a_student_function_returns_arrive_as_plain_data() -> TestResult {
    assert_eq!(
        checked_with(TABLE_CHECKS, &[TABLES], 60).await?,
        [
            CheckResult::passed("table", 1),
            CheckResult::passed("series", 1),
            CheckResult::passed("array", 1)
        ]
    );
    Ok(())
}
