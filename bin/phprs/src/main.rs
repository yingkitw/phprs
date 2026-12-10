//! PHP-RS Unified CLI
//!
//! Single binary with three commands:
//! - `phprs run <file>`   — Execute a PHP file
//! - `phprs serve`        — Start the web playground server
//! - `phprs pkg <cmd>`    — Package manager (Composer-compatible)

mod pkg;
mod server;

use clap::{Parser, Subcommand};
use env_logger::Env;

#[derive(Parser)]
#[command(name = "phprs")]
#[command(version = env!("CARGO_PKG_VERSION"))]
#[command(about = "PHP interpreter, server, and package manager written in Rust")]
struct Cli {
    /// Sets the level of verbosity
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    verbose: u8,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Execute a PHP file
    Run {
        /// PHP file to execute
        file: String,
    },

    /// Start the web playground server
    Serve {
        /// Port to listen on
        #[arg(short, long, default_value = "3080")]
        port: u16,
    },

    /// Package manager (Composer-compatible)
    Pkg {
        #[command(subcommand)]
        command: pkg::PkgCommands,
    },
}

fn main() -> anyhow::Result<()> {
    let env = Env::default()
        .filter_or("PHPRS_LOG_LEVEL", "info")
        .write_style_or("PHPRS_LOG_STYLE", "always");
    env_logger::try_init_from_env(env)?;

    let cli = Cli::parse();

    match cli.command {
        Commands::Run { file } => cmd_run(&file),
        Commands::Serve { port } => {
            server::start(port);
            Ok(())
        }
        Commands::Pkg { command } => {
            // Only the package manager talks to the network, so only it
            // needs an async runtime. A current-thread runtime avoids
            // spawning worker threads (and their stacks) for `run`/`serve`.
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(pkg::execute(command))
        }
    }
}

/// Execute a PHP file
fn cmd_run(filename: &str) -> anyhow::Result<()> {
    use phprs::engine::compile::compile_file_with_functions;
    use phprs::engine::vm::{ExecuteData, execute_ex};
    use phprs::php::output::{php_output_end, php_output_start};
    use std::sync::Arc;

    let (op_array, function_table) = compile_file_with_functions(filename)
        .map_err(|e| anyhow::anyhow!("Compile error: {}", e))?;

    let _ = php_output_start();
    let mut ed = ExecuteData::new();
    ed.function_table = Some(Arc::new(function_table));
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = php_output_end().unwrap_or_default();

    print!("{}", output);
    if let Some(code) = ed.exit_requested {
        std::process::exit(code as i32);
    }
    if result == phprs::engine::types::PhpResult::Failure
        && let Some(thrown) = ed.pending_exception.take()
    {
        let (class, message) =
            phprs::engine::vm::exception_dispatch::thrown_class_and_message(&thrown);
        eprintln!("PHP Fatal error:  Uncaught {}: {}", class, message);
        std::process::exit(255);
    }
    Ok(())
}
