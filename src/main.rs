use std::io;

use clap::Parser;
use ddns::cli::{opt::Opt, run::run};

#[tokio::main]
async fn main() -> io::Result<()> {
  run(Opt::parse()).await?;
  Ok(())
}
