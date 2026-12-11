use clap::{Parser, Subcommand};
#[cfg(feature = "completions")]
use clap_complete::Shell;

#[derive(Parser, Debug)]
#[command(version, about, author)]
pub struct Opt {
  #[arg(long, short = 'c', default_value = "./config.json")]
  pub config: String,
  #[command(subcommand)]
  pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
  Run {
    #[arg(long, short = 'd')]
    domains: Option<Vec<String>>,
  },
  Watch {
    #[arg(long, short = 'd')]
    domains: Option<Vec<String>>,
    #[arg(long = "interval-in-seconds", short = 'i', default_value = "3600")]
    interval_in_seconds: u64,
  },

  #[cfg(feature = "completions")]
  Completions { shell: Shell },
}
