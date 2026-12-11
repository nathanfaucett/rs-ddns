use std::io;

use clap::CommandFactory;
use clap_complete::{Shell, generate};

use super::opt::Opt;

pub fn run(shell: Shell) {
  generate(shell, &mut Opt::command(), "ddns", &mut io::stdout())
}
