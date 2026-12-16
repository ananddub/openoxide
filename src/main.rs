use std::process::ExitCode;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator...
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

const MAX_DEFAULT_WORKERS: usize = 4;

fn main() -> ExitCode {
    // The framework builds the Tokio runtime itself, and Tokio reads this variable when it does.
    if std::env::var_os("TOKIO_WORKER_THREADS").is_none() {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        // SAFETY: no other thread has started yet; the framework spawns its runtime inside `run`.
        unsafe { std::env::set_var("TOKIO_WORKER_THREADS", cores.min(MAX_DEFAULT_WORKERS).to_string()) };
    }

    app::configure().run()
}
