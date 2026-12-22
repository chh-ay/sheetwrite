use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let status = sheetwrite_command_line::run(
        std::env::args_os(),
        // Not locked, because the server of `mcp` writes to them from other threads.
        &mut io::stdout(),
        &mut io::stderr(),
    );

    ExitCode::from(status.code())
}
