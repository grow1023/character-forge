// Entry point. Stdout carries the MCP protocol only; every log line goes to stderr
// (crit.stdout-clean). No log line contains an environment value or artifact text.
use std::process::ExitCode;
use std::sync::Arc;

use rmcp::ServiceExt;
use tokio::sync::Notify;
use ultron_core::shutdown::{EofWatch, GRACE, stop_signal};
use ultron_core::{VERSION, config::Config, engine::Engine, server::UltronServer};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let cfg = match Config::from_env() {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("ultron-core: {err}");
            return ExitCode::from(2);
        }
    };
    let engine = match Engine::open(cfg) {
        Ok(engine) => engine,
        Err(err) => {
            eprintln!("ultron-core: cannot open the store: {}", err.log_kind());
            return ExitCode::from(3);
        }
    };
    eprintln!("ultron-core {VERSION}: serving MCP on stdio");
    let eof = Arc::new(Notify::new());
    // rmcp's stdio codec discards an incoming line above 16 MiB (DEFAULT_MAX_LINE_LENGTH).
    let transport = (
        EofWatch::new(tokio::io::stdin(), Arc::clone(&eof)),
        tokio::io::stdout(),
    );
    let service = match UltronServer::new(engine).serve(transport).await {
        Ok(service) => service,
        Err(_) => {
            eprintln!("ultron-core: MCP initialization failed");
            return ExitCode::from(4);
        }
    };
    let waiting = service.waiting();
    tokio::pin!(waiting);
    let ended = tokio::select! {
        r = &mut waiting => Some(r.is_ok()),
        _ = eof.notified() => None,
        _ = stop_signal() => None,
    };
    let ok = match ended {
        Some(ok) => ok,
        // Short grace for calls in flight; then main returns and the runtime drops them.
        None => tokio::time::timeout(GRACE, &mut waiting)
            .await
            .map_or(true, |r| r.is_ok()),
    };
    if !ok {
        eprintln!("ultron-core: MCP service ended with an error");
        return ExitCode::from(5);
    }
    eprintln!("ultron-core: stdin closed or stop requested, exiting");
    ExitCode::SUCCESS
}
