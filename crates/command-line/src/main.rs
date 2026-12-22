use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let status = sheetwrite_command_line::run(
        std::env::args_os(),
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    );

    ExitCode::from(status.code())
}
