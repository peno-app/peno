//! `daemond`: background host for paired mobile sessions.

use std::path::PathBuf;

fn main() {
    let mut dir = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dir" => dir = args.next().map(PathBuf::from),
            _ => {}
        }
    }
    let dir = dir.unwrap_or_else(native_agent_daemon::local::state_dir);
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("daemond: cannot start runtime: {error}");
            std::process::exit(1);
        }
    };
    if let Err(error) = runtime.block_on(native_agent_daemon::server::serve(dir)) {
        eprintln!("daemond: {error}");
        std::process::exit(1);
    }
}
