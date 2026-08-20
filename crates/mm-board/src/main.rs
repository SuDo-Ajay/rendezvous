// The board binary

use anyhow::{bail, Context, Result};
use clap::Parser;
use mm_board::http::{router_with_app_and_limits, BoardState};
use mm_board::limits::{Limiter, Limits};
use mm_board::log::Log;
use mm_wire::sortition::EpochSchedule;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;

#[derive(Parser, Debug)]
#[command(name = "mm-board", about = "Authenticated append-only bulletin board")]
struct Args {
    // Address to bind
    #[arg(long, default_value = "0.0.0.0:8080")]
    bind: String,

    // Persist the log here
    #[arg(long)]
    log_file: Option<PathBuf>,

    // Paillier modulus width the committee is configured for
    #[arg(long, default_value_t = 3072)]
    paillier_bits: usize,

    // Label carried into the startup manifest
    #[arg(long)]
    run_id: Option<String>,

    #[arg(long)]
    trace_http: bool,

    // Sustained appends per second per client address
    #[arg(long, default_value_t = 60.0)]
    append_rate: f64,

    // How far a client may burst above the sustained rate
    #[arg(long, default_value_t = 300.0)]
    append_burst: f64,

    // Stop accepting posts at this many records
    #[arg(long, default_value_t = 1_000_000)]
    max_records: u64,

    // Concurrent subscribers
    #[arg(long, default_value_t = 512)]
    max_subscribers: usize,

    #[arg(long)]
    trust_forwarded_for: bool,

    // How long a committee serves before the draw is rerun in seconds
    #[arg(long, default_value_t = 3600)]
    epoch_secs: u64,

    /// When epoch 0 began
    #[arg(long)]
    epoch_genesis_ms: Option<u64>,

    // Serve a built web app from this directory alongside the API
    #[arg(long)]
    app_dir: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub bind: SocketAddr,
    pub limits: Limits,
    pub epoch_secs: u64,
    pub epoch_genesis_ms: Option<u64>,
    pub trust_forwarded_for: bool,
    pub app_dir: Option<PathBuf>,
    pub log_file: Option<PathBuf>,
    pub paillier_bytes: usize,
    pub run_id: String,
    pub trace_http: bool,
}

impl Config {
    fn from_args(a: Args) -> Result<Config> {
        if a.paillier_bits % 8 != 0 {
            bail!(
                "--paillier-bits must be a multiple of 8, got {}",
                a.paillier_bits
            );
        }
        if a.paillier_bits < 1024 {
            bail!(
                "--paillier-bits {} is far below any usable security level",
                a.paillier_bits
            );
        }
        let bind: SocketAddr = a
            .bind
            .parse()
            .with_context(|| format!("--bind {:?} is not host:port", a.bind))?;

        if let Some(d) = &a.app_dir {
            if !d.is_dir() {
                bail!("--app-dir {} is not a directory", d.display());
            }
        }
        if a.append_rate <= 0.0 || a.append_burst < 1.0 {
            bail!("--append-rate must be positive and --append-burst at least 1");
        }
        if a.epoch_secs == 0 {
            bail!("--epoch-secs must be positive; an epoch of zero length has no committee");
        }
        Ok(Config {
            bind,
            epoch_secs: a.epoch_secs,
            epoch_genesis_ms: a.epoch_genesis_ms,
            limits: Limits {
                append_rate: a.append_rate,
                append_burst: a.append_burst,
                max_records: (a.max_records > 0).then_some(a.max_records),
                max_subscribers: a.max_subscribers,
            },
            trust_forwarded_for: a.trust_forwarded_for,
            app_dir: a.app_dir,
            log_file: a.log_file,
            paillier_bytes: a.paillier_bits / 8,
            run_id: a.run_id.unwrap_or_else(|| format!("run-{}", now_ms())),
            trace_http: a.trace_http,
        })
    }
}

// Startup manifest
#[derive(serde::Serialize)]
struct Manifest<'a> {
    run_id: &'a str,
    bind: String,
    paillier_bits: usize,
    persistent: bool,
    records_at_start: u64,
    started_at_ms: u64,
    tcp_nodelay: bool,
    serving_app: bool,
    append_rate: f64,
    max_records: Option<u64>,
    epoch_genesis_ms: u64,
    epoch_secs: u64,
    trust_forwarded_for: bool,
    // True when the process is configured such that timings are meaningful
    measurement_safe: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::from_args(Args::parse())?;
    init_tracing(&config);

    let log = Arc::new(
        Log::open(config.log_file.as_deref(), config.paillier_bytes)
            .context("opening the board log")?,
    );

    let listener = TcpListener::bind(config.bind)
        .await
        .with_context(|| format!("binding {}", config.bind))?;
    let local = listener.local_addr()?;

    let schedule = resolve_schedule(&config, &log);
    let manifest = Manifest {
        run_id: &config.run_id,
        bind: local.to_string(),
        paillier_bits: config.paillier_bytes * 8,
        persistent: config.log_file.is_some(),
        records_at_start: log.len(),
        started_at_ms: now_ms(),
        tcp_nodelay: true,
        serving_app: config.app_dir.is_some(),
        append_rate: config.limits.append_rate,
        max_records: config.limits.max_records,
        epoch_genesis_ms: schedule.genesis_ms,
        epoch_secs: config.epoch_secs,
        trust_forwarded_for: config.trust_forwarded_for,
        measurement_safe: !config.trace_http,
    };
    println!("{}", serde_json::to_string(&manifest)?);

    if config.trace_http {
        tracing::warn!(
            "--trace-http is on: every request is logged on the append path. \
             Discard any measurement taken from this process."
        );
    }
    tracing::info!(%local, run_id = %config.run_id, records = log.len(), "board ready");

    serve(&config, log, listener, shutdown_signal()).await
}

// Run the server until shutdown resolves
pub async fn serve(
    config: &Config,
    log: Arc<Log>,
    listener: TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<()> {
    let schedule = resolve_schedule(config, &log);

    let state = BoardState {
        log,
        limiter: Arc::new(Limiter::new(config.limits)),
        schedule,
        trust_forwarded_for: config.trust_forwarded_for,
    };
    let mut app = router_with_app_and_limits(state, config.app_dir.as_deref());
    if config.trace_http {
        app = app.layer(tower_http::trace::TraceLayer::new_for_http());
    }

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .tcp_nodelay(true)
    .with_graceful_shutdown(shutdown)
    .await
    .context("server error")?;

    tracing::info!("board shut down cleanly");
    Ok(())
}

// The calendar this board runs on
fn resolve_schedule(config: &Config, log: &Log) -> EpochSchedule {
    let genesis_ms = config.epoch_genesis_ms.unwrap_or_else(|| {
        log.range(0, 1)
            .first()
            .map(|r| r.posted_at_ms)
            .unwrap_or_else(now_ms)
    });
    EpochSchedule {
        genesis_ms,
        duration_ms: config.epoch_secs.saturating_mul(1000),
    }
}

fn init_tracing(config: &Config) {
    let default = if config.trace_http {
        "info,tower_http=debug"
    } else {
        "info"
    };
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
}

/// Ctrl C or SIGTERM. SIGTERM matters because that is what a harness or an init system sends
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("shutdown signal received, draining");
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_board::http::HeadInfo;

    fn parse(args: &[&str]) -> Result<Config> {
        let mut v = vec!["mm-board"];
        v.extend_from_slice(args);
        Config::from_args(Args::try_parse_from(v)?)
    }

    #[test]
    fn defaults_are_the_production_parameters() {
        let c = parse(&[]).unwrap();
        assert_eq!(c.paillier_bytes * 8, 3072);
        assert_eq!(c.bind.port(), 8080);
        assert!(
            c.bind.ip().is_unspecified(),
            "must default to reachable from other hosts"
        );
        assert!(c.log_file.is_none());
        assert!(!c.trace_http);
    }

    #[test]
    fn paillier_bits_must_be_a_whole_number_of_bytes() {
        assert!(parse(&["--paillier-bits", "3073"]).is_err());
        assert!(parse(&["--paillier-bits", "2048"]).is_ok());
    }

    #[test]
    fn absurdly_small_paillier_is_refused() {
        assert!(parse(&["--paillier-bits", "512"]).is_err());
    }

    #[test]
    fn a_bad_bind_address_fails_at_startup_not_at_first_request() {
        assert!(parse(&["--bind", "not-an-address"]).is_err());
        assert!(parse(&["--bind", "127.0.0.1:9999"]).is_ok());
    }

    #[test]
    fn run_id_is_generated_when_absent() {
        assert!(!parse(&[]).unwrap().run_id.is_empty());
        assert_eq!(parse(&["--run-id", "exp7"]).unwrap().run_id, "exp7");
    }

    async fn boot(paillier_bytes: usize) -> (String, tokio::sync::oneshot::Sender<()>) {
        let config = Config {
            bind: "127.0.0.1:0".parse().unwrap(),
            limits: Limits::default(),
            epoch_secs: 3600,
            epoch_genesis_ms: None,
            trust_forwarded_for: false,
            app_dir: None,
            log_file: None,
            paillier_bytes,
            run_id: "test".into(),
            trace_http: false,
        };
        let log = Arc::new(Log::ephemeral(paillier_bytes));
        let listener = TcpListener::bind(config.bind).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(async move {
            serve(&config, log, listener, async {
                let _ = rx.await;
            })
            .await
            .unwrap();
        });
        (format!("http://{}", addr), tx)
    }

    async fn get(url: &str) -> (u16, Vec<u8>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (addr, path) = url.trim_start_matches("http://").split_once('/').unwrap();
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        s.set_nodelay(true).unwrap();
        let req = format!(
            "GET /{} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            path, addr
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).await.unwrap();
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let status: u16 = std::str::from_utf8(&raw[9..12]).unwrap().parse().unwrap();
        (status, raw[split + 4..].to_vec())
    }

    #[tokio::test]
    async fn a_booted_board_serves_and_shuts_down() {
        let (base, stop) = boot(384).await;

        let (status, body) = get(&format!("{}/head", base)).await;
        assert_eq!(status, 200);
        let info: HeadInfo = serde_json::from_slice(&body).unwrap();
        assert_eq!(info.len, 0);

        stop.send(()).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let addr = base.trim_start_matches("http://");
        assert!(
            tokio::net::TcpStream::connect(addr).await.is_err(),
            "graceful shutdown must actually release the socket"
        );
    }

    #[tokio::test]
    async fn head_publishes_the_configured_paillier_width() {
        let (base, stop) = boot(256).await;
        let (_, body) = get(&format!("{}/head", base)).await;
        let info: HeadInfo = serde_json::from_slice(&body).unwrap();
        assert_eq!(info.paillier_bits, 2048);
        let _ = stop.send(());
    }

    #[tokio::test]
    async fn the_api_carries_cross_origin_isolation_headers() {
        let (base, stop) = boot(384).await;
        let addr = base.trim_start_matches("http://");
        let raw = {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
            s.write_all(
                format!("GET /head HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
            let mut buf = Vec::new();
            s.read_to_end(&mut buf).await.unwrap();
            String::from_utf8_lossy(&buf).to_lowercase()
        };
        assert!(
            raw.contains("cross-origin-opener-policy: same-origin"),
            "{raw}"
        );
        assert!(raw.contains("cross-origin-embedder-policy: require-corp"));
        assert!(raw.contains("cross-origin-resource-policy: cross-origin"));
        let _ = stop.send(());
    }

    #[test]
    fn a_missing_app_dir_fails_at_startup() {
        assert!(parse(&["--app-dir", "/definitely/not/here"]).is_err());
    }

    #[test]
    fn forwarded_for_is_off_unless_asked_for() {
        assert!(!parse(&[]).unwrap().trust_forwarded_for);
        assert!(
            parse(&["--trust-forwarded-for"])
                .unwrap()
                .trust_forwarded_for
        );
    }

    #[test]
    fn limits_default_generously_and_can_be_disabled() {
        let c = parse(&[]).unwrap();
        assert_eq!(c.limits.append_rate, 60.0);
        assert_eq!(c.limits.max_records, Some(1_000_000));
        assert_eq!(
            parse(&["--max-records", "0"]).unwrap().limits.max_records,
            None
        );
    }

    #[test]
    fn a_nonsensical_rate_fails_at_startup() {
        assert!(parse(&["--append-rate", "0"]).is_err());
        assert!(parse(&["--append-burst", "0"]).is_err());
    }

    #[test]
    fn the_manifest_records_whether_timings_can_be_trusted() {
        let clean = Manifest {
            run_id: "r",
            bind: "0.0.0.0:8080".into(),
            paillier_bits: 3072,
            persistent: false,
            records_at_start: 0,
            started_at_ms: 1,
            tcp_nodelay: true,
            serving_app: false,
            append_rate: 60.0,
            max_records: Some(1_000_000),
            epoch_genesis_ms: 0,
            epoch_secs: 3600,
            trust_forwarded_for: false,
            measurement_safe: true,
        };
        let json = serde_json::to_string(&clean).unwrap();
        assert!(json.contains("\"measurement_safe\":true"));
        assert!(json.contains("\"tcp_nodelay\":true"));
    }
}
