use std::env;
use std::sync::Arc;
use std::time::{Duration, Instant};
use synapse_rs::api::{build_router_with_static, AppState};
use synapse_rs::bench::run_benchmark;
use synapse_rs::db::SynapseDb;
use synapse_rs::sync::sync_due_feeds;
use tokio::net::TcpListener;
use tokio::sync::RwLock;

fn print_help() {
    println!(
        "synapse-rs — Native Zero-JSDOM Rust Engine for Synapse RSS++

Usage:
  synapse-rs serve [--db <path>] [--port <port>] [--static-dir <dir>] [--sync-interval-secs <secs>]
  synapse-rs healthcheck [--url <url>]
  synapse-rs bench [--iterations <n>]
"
    );
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let subcmd = args.first().map(|s| s.as_str()).unwrap_or("serve");

    match subcmd {
        "-h" | "--help" | "help" => {
            print_help();
        }
        "bench" => {
            let mut iters: usize = 100;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--iterations" && i + 1 < args.len() {
                    iters = args[i + 1].parse().unwrap_or(100);
                    i += 2;
                } else if let Ok(n) = args[i].parse::<usize>() {
                    iters = n;
                    i += 1;
                } else {
                    i += 1;
                }
            }
            let report = run_benchmark(iters);
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
        }
        "healthcheck" => {
            let mut url = env::var("SYNAPSE_HEALTH_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:3000/api/health".to_string());
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--url" && i + 1 < args.len() {
                    url = args[i + 1].clone();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .expect("Failed to build HTTP client");
            match client.get(&url).send().await {
                Ok(resp) if resp.status().is_success() => std::process::exit(0),
                Ok(resp) => {
                    eprintln!("[synapse-rs] Healthcheck failed: HTTP {}", resp.status());
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!("[synapse-rs] Healthcheck error: {e}");
                    std::process::exit(1);
                }
            }
        }
        "serve" => {
            let mut db_path =
                env::var("SYNAPSE_DB_PATH").unwrap_or_else(|_| "./data/synapse.db".to_string());
            let mut static_dir = env::var("SYNAPSE_STATIC_DIR").ok();
            let mut port: u16 = env::var("SYNAPSE_PORT")
                .ok()
                .and_then(|p| p.parse().ok())
                .unwrap_or(3000);
            let mut sync_interval_secs: u64 = 1500;

            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--db" if i + 1 < args.len() => {
                        db_path = args[i + 1].clone();
                        i += 2;
                    }
                    "--static-dir" if i + 1 < args.len() => {
                        static_dir = Some(args[i + 1].clone());
                        i += 2;
                    }
                    "--port" if i + 1 < args.len() => {
                        port = args[i + 1].parse().unwrap_or(3000);
                        i += 2;
                    }
                    "--sync-interval-secs" if i + 1 < args.len() => {
                        sync_interval_secs = args[i + 1].parse().unwrap_or(1800);
                        i += 2;
                    }
                    _ => i += 1,
                }
            }

            if db_path != ":memory:" {
                if let Some(parent) = std::path::Path::new(&db_path).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }

            let db = if db_path == ":memory:" {
                SynapseDb::open_in_memory().expect("Failed to open in-memory SQLite")
            } else {
                SynapseDb::open(&db_path).expect("Failed to open SQLite database")
            };

            if let Ok(purged) = db.purge_non_english_items() {
                if purged > 0 {
                    eprintln!("[synapse-rs] Startup hygiene purged {purged} non-English feed item(s).");
                }
            }
            if let Ok(upgraded) = db.enable_auto_full_fetch_for_rss_feeds() {
                if upgraded > 0 {
                    eprintln!("[synapse-rs] Enabled default auto_full_fetch on {upgraded} RSS feed(s).");
                }
            }

            let telemetry = Arc::new(RwLock::new(None));

            if sync_interval_secs > 0 {
                let bg_db = db.clone();
                let bg_tel = telemetry.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    loop {
                        let _ = sync_due_feeds(bg_db.clone(), bg_tel.clone(), 8).await;
                        tokio::time::sleep(Duration::from_secs(sync_interval_secs)).await;
                    }
                });
            }

            let shutdown_db = db.clone();
            let state = AppState {
                db,
                started_at: Instant::now(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                sync_telemetry: telemetry,
            };

            let app = build_router_with_static(state, static_dir.as_deref());
            let bind_addr = format!("0.0.0.0:{port}");
            let listener = TcpListener::bind(&bind_addr)
                .await
                .expect("Failed to bind TCP listener");
            eprintln!(
                "[synapse-rs] Listening on http://{bind_addr} (db={db_path}, static={})",
                static_dir.as_deref().unwrap_or("none")
            );
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .expect("Server error");

            if let Ok(conn) = shutdown_db.lock_conn() {
                let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            }
            eprintln!("[synapse-rs] Graceful shutdown complete.");
        }
        other => {
            eprintln!("Unknown subcommand '{other}'.");
            print_help();
            std::process::exit(1);
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            eprintln!("[synapse-rs] Received SIGINT, draining in-flight requests...");
        }
        _ = terminate => {
            eprintln!("[synapse-rs] Received SIGTERM, draining in-flight requests...");
        }
    }
}
