// Without it Windows opens a black window beside ours. Whoever types a command still gets its answer.
#![windows_subsystem = "windows"]

use std::process::ExitCode;

fn main() -> ExitCode {
    zenith_installer::run(&zenith_installer::PROGRAM, std::env::args_os().skip(1).collect())
}
