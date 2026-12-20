//! `scanopy`: installs and manages Scanopy daemons and servers. See [`scanopy::installer::cli`].

use clap::Parser;
use scanopy::installer::cli::{Cli, run};

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(run(cli))
}
