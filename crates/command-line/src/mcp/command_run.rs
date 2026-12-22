use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use sheetwrite_document::{Problem, ProblemCode};

use crate::report::{ExitStatus, Failure};

/// An agent keeps every answer in its context. The commands are asked for much less; this is the
/// end for what they can't cut, such as very long texts in a single row.
const ANSWER_BYTES_MAX: u64 = 200_000;

/// How long to wait before looking again whether the process has ended.
const FIRST_PAUSE: Duration = Duration::from_millis(1);
const LONGEST_PAUSE: Duration = Duration::from_millis(20);

/// A command line of this program.
#[derive(Debug)]
pub(super) struct ProgramCommand {
    pub(super) folder: PathBuf,
    pub(super) arguments: Vec<OsString>,
    pub(super) input: String,
}

pub(super) struct Answer {
    pub(super) text: String,
    pub(super) is_failure: bool,
}

pub(super) struct CommandRun {
    program: PathBuf,
    command: ProgramCommand,
    time_limit: Duration,
    is_stopped: Arc<AtomicBool>,
}

/// Ends the process when nobody waits for its answer any more, as after a cancelled call.
pub(super) struct StopWhenDropped(Arc<AtomicBool>);

impl StopWhenDropped {
    pub(super) fn of(run: &CommandRun) -> Self {
        Self(Arc::clone(&run.is_stopped))
    }
}

impl Drop for StopWhenDropped {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Answer {
    pub(super) fn refusal(problem: &Problem) -> Self {
        let failure = Failure::new(ExitStatus::Refused, vec![problem.clone()]);
        let mut json = Vec::new();
        // Nothing can fail while writing to memory.
        let _infallible = failure.write_json(&mut json);
        Self {
            text: String::from_utf8_lossy(&json).into_owned(),
            is_failure: true,
        }
    }
}

impl CommandRun {
    pub(super) fn new(program: PathBuf, command: ProgramCommand, time_limit: Duration) -> Self {
        Self {
            program,
            command,
            time_limit,
            is_stopped: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(super) fn answer(self) -> Answer {
        self.run().unwrap_or_else(|error| {
            let message = format!("The command could not be run: {error}");
            Answer::refusal(&Problem::new(ProblemCode::FileAccess, message))
        })
    }

    fn run(self) -> io::Result<Answer> {
        let mut child = Command::new(&self.program)
            .args(&self.command.arguments)
            .current_dir(&self.command.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;

        let mut input = child.stdin.take();
        let output = child.stdout.take();
        let typed = self.command.input;
        // The command may end without reading its input, so a failure here says nothing.
        let writer =
            thread::spawn(move || input.as_mut().map(|pipe| pipe.write_all(typed.as_bytes())));
        let reader = thread::spawn(move || {
            let mut text = Vec::new();
            let mut limited = output.map(|pipe| pipe.take(ANSWER_BYTES_MAX + 1));
            let read = limited
                .as_mut()
                .map_or(Ok(0), |pipe| pipe.read_to_end(&mut text));
            read.map(|_| text)
        });

        let exit_code = wait(&mut child, self.time_limit, &self.is_stopped)?;
        let _written = writer.join();
        let read = reader
            .join()
            .map_err(|_panic| io::Error::other("no output"))?;
        let bytes = read?;

        let Some(code) = exit_code else {
            let seconds = self.time_limit.as_secs();
            let message = format!("The command took longer than {seconds} s and was stopped.");
            return Ok(Answer::refusal(&Problem::new(
                ProblemCode::TimeLimit,
                message,
            )));
        };

        if u64::try_from(bytes.len()).is_ok_and(|size| size > ANSWER_BYTES_MAX) {
            let message = format!("The answer has more than {ANSWER_BYTES_MAX} bytes.");
            return Ok(Answer::refusal(&Problem::new(
                ProblemCode::AnswerTooLarge,
                message,
            )));
        }

        let is_done = [ExitStatus::Done, ExitStatus::Found]
            .iter()
            .any(|status| i32::from(status.code()) == code);
        Ok(Answer {
            text: String::from_utf8_lossy(&bytes).trim_end().to_owned(),
            is_failure: !is_done,
        })
    }
}

/// The exit code, or `None` when the process was stopped.
fn wait(
    child: &mut Child,
    time_limit: Duration,
    is_stopped: &AtomicBool,
) -> io::Result<Option<i32>> {
    let start = Instant::now();
    let mut pause = FIRST_PAUSE;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.code());
        }

        if start.elapsed() >= time_limit || is_stopped.load(Ordering::Relaxed) {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }

        thread::sleep(pause);
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}
