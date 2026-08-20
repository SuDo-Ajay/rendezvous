// Experiment orchestration and analysis

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "mm-harness",
    about = "Run and analyse matchmaking latency experiments"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Local(LocalArgs),
    Probe(ProbeArgs),
    Analyse(AnalyseArgs),
}

// One user process's output, as mm-client user prints it
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserRun {
    pub kind: String,
    pub user_id: String,
    pub peer_id: String,
    pub pair_id: String,
    pub submitted_like: bool,
    pub outcome: String,
    pub latency: Option<Latency>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Latency {
    pub pair_hex: String,
    pub role: String,
    pub was_second: bool,
    pub submitted_wall_ms: u64,
    pub prepare_us: u64,
    #[serde(default)]
    pub second_submission_us: Option<u64>,
    pub first_share_us: Option<u64>,
    pub last_share_us: Option<u64>,
    pub reconstruct_us: Option<u64>,
    pub completed_us: Option<u64>,
    pub shares_seen: usize,
    pub reconnects: u32,
}

#[derive(Debug, Default, Serialize)]
pub struct Discards {
    pub reconnected: usize,
    pub committee_reconnected: usize,
    pub inconsistent: usize,
    pub incomplete: usize,
    pub first_submitter: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct MemberOutage {
    pub at_ms: u64,
}

// Wall-clock window a run actually measured, for cross referencing outages
fn measured_window(l: &Latency) -> Option<(u64, u64)> {
    let start = l.submitted_wall_ms + l.second_submission_us? / 1000;
    let end = l.submitted_wall_ms + l.completed_us? / 1000;
    Some((start, end))
}

// Split runs into the ones that measure the protocol and the ones that do not
pub fn select(runs: &[UserRun]) -> (Vec<Latency>, Discards) {
    select_with_outages(runs, &[])
}

pub fn select_with_outages(runs: &[UserRun], outages: &[MemberOutage]) -> (Vec<Latency>, Discards) {
    let mut keep = Vec::new();
    let mut d = Discards::default();
    for r in runs {
        let Some(l) = r.latency.clone() else {
            d.incomplete += 1;
            continue;
        };
        if r.outcome == "inconsistent" {
            d.inconsistent += 1;
        } else if !l.was_second {
            d.first_submitter += 1;
        } else if l.reconnects > 0 {
            d.reconnected += 1;
        } else if l.completed_us.is_none() || l.shares_seen != 3 {
            d.incomplete += 1;
        } else if measured_window(&l).map_or(false, |(a, b)| {
            outages
                .iter()
                .any(|o| o.at_ms + 1000 >= a && o.at_ms <= b + 1000)
        }) {
            d.committee_reconnected += 1;
        } else {
            keep.push(l);
        }
    }
    (keep, d)
}

#[derive(Debug, Serialize)]
pub struct Stats {
    pub n: usize,
    pub min: u64,
    pub p50: u64,
    pub p90: u64,
    pub p95: u64,
    pub max: u64,
    pub mean: f64,
    pub stddev: f64,
}

// Nearest rank percentile on the sorted sample
pub fn percentile(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil().max(1.0) as usize;
    sorted[rank.min(sorted.len()) - 1]
}

pub fn stats(values: &[u64]) -> Option<Stats> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_unstable();
    let n = v.len();
    let mean = v.iter().map(|x| *x as f64).sum::<f64>() / n as f64;
    let var = v.iter().map(|x| (*x as f64 - mean).powi(2)).sum::<f64>() / n as f64;
    Some(Stats {
        n,
        min: v[0],
        p50: percentile(&v, 50.0),
        p90: percentile(&v, 90.0),
        p95: percentile(&v, 95.0),
        max: v[n - 1],
        mean,
        stddev: var.sqrt(),
    })
}

#[derive(Debug, Serialize)]
pub struct Summary {
    pub kept: usize,
    pub discarded: Discards,
    pub completed_us: Option<Stats>,
    pub prepare_us: Option<Stats>,
    pub to_first_share_us: Option<Stats>,
    pub straggler_spread_us: Option<Stats>,
}

pub fn summarise(runs: &[UserRun]) -> Summary {
    summarise_with_outages(runs, &[])
}

pub fn summarise_with_outages(runs: &[UserRun], outages: &[MemberOutage]) -> Summary {
    let (keep, discarded) = select_with_outages(runs, outages);
    let completed: Vec<u64> = keep.iter().filter_map(|l| l.completed_us).collect();
    let prepare: Vec<u64> = keep.iter().map(|l| l.prepare_us).collect();
    let first: Vec<u64> = keep.iter().filter_map(|l| l.first_share_us).collect();
    let spread: Vec<u64> = keep
        .iter()
        .filter_map(|l| Some(l.last_share_us?.saturating_sub(l.first_share_us?)))
        .collect();

    Summary {
        kept: keep.len(),
        discarded,
        completed_us: stats(&completed),
        prepare_us: stats(&prepare),
        to_first_share_us: stats(&first),
        straggler_spread_us: stats(&spread),
    }
}

pub fn to_csv(runs: &[UserRun]) -> String {
    let mut out = String::from(
        "pair_id,role,was_second,outcome,prepare_us,first_share_us,last_share_us,\
         reconstruct_us,completed_us,shares_seen,reconnects,submitted_wall_ms,kept\n",
    );
    for r in runs {
        let Some(l) = &r.latency else { continue };
        let kept = l.was_second
            && l.reconnects == 0
            && r.outcome != "inconsistent"
            && l.completed_us.is_some()
            && l.shares_seen == 3;
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            l.pair_hex,
            l.role,
            l.was_second,
            r.outcome,
            l.prepare_us,
            opt(l.first_share_us),
            opt(l.last_share_us),
            opt(l.reconstruct_us),
            opt(l.completed_us),
            l.shares_seen,
            l.reconnects,
            l.submitted_wall_ms,
            kept,
        ));
    }
    out
}

fn opt(v: Option<u64>) -> String {
    v.map(|x| x.to_string()).unwrap_or_default()
}

pub fn read_outages(dir: &Path) -> Result<Vec<MemberOutage>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().map_or(true, |e| e != "jsonl") {
            continue;
        }
        for line in std::fs::read_to_string(&path)?.lines() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) {
                if v["kind"] == "member_reconnect" {
                    if let Some(at) = v["at_ms"].as_u64() {
                        out.push(MemberOutage { at_ms: at });
                    }
                }
            }
        }
    }
    Ok(out)
}

pub fn read_runs(dir: &Path) -> Result<Vec<UserRun>> {
    let mut runs = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path
            .extension()
            .map_or(true, |e| e != "jsonl" && e != "json")
        {
            continue;
        }
        for line in std::fs::read_to_string(&path)?.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Ok(r) = serde_json::from_str::<UserRun>(line) {
                if r.kind == "user_run" {
                    runs.push(r);
                }
            }
        }
    }
    Ok(runs)
}

#[derive(Args)]
struct AnalyseArgs {
    #[arg(long)]
    dir: PathBuf,
    #[arg(long)]
    csv: Option<PathBuf>,
}

#[derive(Args)]
struct ProbeArgs {
    #[arg(long)]
    board: String,
    #[arg(long, default_value_t = 20)]
    samples: usize,
    #[arg(long, default_value_t = 3072)]
    paillier_bits: usize,
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
struct LocalArgs {
    #[arg(long, default_value_t = 10)]
    pairs: usize,
    #[arg(long, default_value_t = 3072)]
    paillier_bits: usize,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    bin_dir: Option<PathBuf>,
    #[arg(long, default_value_t = 18080)]
    port: u16,
    #[arg(long, default_value_t = 120)]
    timeout_secs: u64,
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Analyse(a) => analyse(a),
        Cmd::Probe(a) => probe(a).await,
        Cmd::Local(a) => local(a).await,
    }
}

fn analyse(a: AnalyseArgs) -> Result<()> {
    let runs = read_runs(&a.dir)?;
    if runs.is_empty() {
        bail!("no user_run records found in {}", a.dir.display());
    }
    let csv_path = a.csv.unwrap_or_else(|| a.dir.join("runs.csv"));
    std::fs::write(&csv_path, to_csv(&runs))?;

    let outages = read_outages(&a.dir).unwrap_or_default();
    let summary = summarise_with_outages(&runs, &outages);
    println!("{}", serde_json::to_string_pretty(&summary)?);
    eprintln!(
        "wrote {} ({} committee outages seen)",
        csv_path.display(),
        outages.len()
    );
    Ok(())
}

async fn probe(a: ProbeArgs) -> Result<()> {
    let board =
        mm_client::board_client::BoardClient::connect(&a.board, a.paillier_bits / 8).await?;
    let o = board.probe_clock(a.samples).await?;
    let json = serde_json::json!({
        "kind": "clock_probe",
        "board": a.board,
        "samples": a.samples,
        "offset_ms": o.offset_ms,
        "rtt_ms": o.rtt_ms,
        "error_bar_ms": o.rtt_ms as f64 / 2.0,
    });
    if let Some(p) = a.out {
        std::fs::write(&p, serde_json::to_string_pretty(&json)?)?;
    }
    println!("{}", json);
    Ok(())
}

struct Procs(Vec<tokio::process::Child>);

impl Drop for Procs {
    fn drop(&mut self) {
        for c in self.0.iter_mut() {
            let _ = c.start_kill();
        }
    }
}

async fn local(a: LocalArgs) -> Result<()> {
    let bin = match a.bin_dir {
        Some(d) => d,
        None => std::env::current_exe()?
            .parent()
            .context("resolving binary directory")?
            .to_path_buf(),
    };
    let board_bin = bin.join("mm-board");
    let client_bin = bin.join("mm-client");
    for b in [&board_bin, &client_bin] {
        if !b.exists() {
            bail!(
                "{} not found; build with --release or pass --bin-dir",
                b.display()
            );
        }
    }

    std::fs::create_dir_all(&a.out)?;
    let keys = a.out.join("keys");
    std::fs::create_dir_all(&keys)?;
    let addr = format!("127.0.0.1:{}", a.port);
    let bits = a.paillier_bits.to_string();

    eprintln!(
        "generating committee keys ({}-bit Paillier, this is the slow part)",
        a.paillier_bits
    );
    for i in 0..3 {
        let out = tokio::process::Command::new(&client_bin)
            .args(["keygen", "--keystore"])
            .arg(keys.join(format!("c{i}.json")))
            .args([
                "--committee",
                "--index",
                &i.to_string(),
                "--epoch",
                "1",
                "--paillier-bits",
                &bits,
            ])
            .output()
            .await?;
        if !out.status.success() {
            bail!(
                "committee keygen {i} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    let pool_size = (a.pairs * 2 + 8).max(16);
    eprintln!("randomiser pool: {pool_size} per key ({} pairs)", a.pairs);

    let mut procs = Procs(Vec::new());
    procs.0.push(
        tokio::process::Command::new(&board_bin)
            .args([
                "--bind",
                &addr,
                "--paillier-bits",
                &bits,
                "--run-id",
                "harness-local",
            ])
            .stdout(std::fs::File::create(a.out.join("board.jsonl"))?)
            .stderr(std::fs::File::create(a.out.join("board.err"))?)
            .spawn()?,
    );
    wait_for_port(&addr, Duration::from_secs(20)).await?;

    for i in 0..3 {
        procs.0.push(
            tokio::process::Command::new(&client_bin)
                .args(["member", "--board", &addr, "--keystore"])
                .arg(keys.join(format!("c{i}.json")))
                .args([
                    "--paillier-bits",
                    &bits,
                    "--pool-size",
                    &pool_size.to_string(),
                ])
                .stdout(std::fs::File::create(
                    a.out.join(format!("member{i}.jsonl")),
                )?)
                .stderr(std::fs::File::create(a.out.join(format!("member{i}.err")))?)
                .spawn()?,
        );
    }
    for i in 0..3 {
        wait_for_line(
            &a.out.join(format!("member{i}.jsonl")),
            "roster_ready",
            Duration::from_secs(180),
        )
        .await
        .with_context(|| format!("member {i} never completed its roster"))?;
    }
    eprintln!("committee up; running {} pairs", a.pairs);

    let mut runs = Vec::new();
    for p in 0..a.pairs {
        let alice_ks = keys.join(format!("alice{p}.json"));
        let bob_ks = keys.join(format!("bob{p}.json"));
        let alice_id = keygen_user(&client_bin, &alice_ks).await?;
        let bob_id = keygen_user(&client_bin, &bob_ks).await?;

        let bob = tokio::process::Command::new(&client_bin)
            .args(["user", "--board", &addr, "--keystore"])
            .arg(&bob_ks)
            .args([
                "--peer",
                &alice_id,
                "--like",
                "--after-peer",
                "--paillier-bits",
                &bits,
            ])
            .args(["--timeout-secs", &a.timeout_secs.to_string()])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .spawn()?;
        let alice = tokio::process::Command::new(&client_bin)
            .args(["user", "--board", &addr, "--keystore"])
            .arg(&alice_ks)
            .args(["--peer", &bob_id, "--like", "--paillier-bits", &bits])
            .args(["--timeout-secs", &a.timeout_secs.to_string()])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .spawn()?;

        for out in [
            alice.wait_with_output().await?,
            bob.wait_with_output().await?,
        ] {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Ok(r) = serde_json::from_str::<UserRun>(line) {
                    runs.push(r);
                }
            }
        }
        if (p + 1) % 5 == 0 {
            eprintln!("  {}/{} pairs", p + 1, a.pairs);
        }
    }

    let path = a.out.join("users.jsonl");
    let body: String = runs
        .iter()
        .map(|r| serde_json::to_string(r).unwrap() + "\n")
        .collect();
    std::fs::write(&path, body)?;
    std::fs::write(a.out.join("runs.csv"), to_csv(&runs))?;

    let outages = read_outages(&a.out).unwrap_or_default();
    if !outages.is_empty() {
        eprintln!(
            "{} committee reconnect(s) seen; overlapping pairs discarded",
            outages.len()
        );
    }
    let summary = summarise_with_outages(&runs, &outages);
    println!("{}", serde_json::to_string_pretty(&summary)?);
    eprintln!("wrote {} and runs.csv", path.display());
    Ok(())
}

async fn keygen_user(client: &Path, keystore: &Path) -> Result<String> {
    let out = tokio::process::Command::new(client)
        .args(["keygen", "--keystore"])
        .arg(keystore)
        .output()
        .await?;
    if !out.status.success() {
        bail!(
            "user keygen failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    Ok(v["user_id"]
        .as_str()
        .context("keygen did not report a user_id")?
        .to_string())
}

async fn wait_for_port(addr: &str, within: Duration) -> Result<()> {
    let deadline = tokio::time::Instant::now() + within;
    while tokio::time::Instant::now() < deadline {
        if tokio::net::TcpStream::connect(addr).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    bail!("{addr} did not open within {within:?}")
}

async fn wait_for_line(path: &Path, needle: &str, within: Duration) -> Result<()> {
    let deadline = tokio::time::Instant::now() + within;
    while tokio::time::Instant::now() < deadline {
        if let Ok(s) = tokio::fs::read_to_string(path).await {
            if s.contains(needle) {
                return Ok(());
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    bail!("{} never contained {needle:?}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(wall: u64, second_us: u64, completed_us: u64) -> UserRun {
        let mut r = run(true, "match", Some(completed_us), 0);
        if let Some(l) = r.latency.as_mut() {
            l.submitted_wall_ms = wall;
            l.second_submission_us = Some(second_us);
        }
        r
    }

    #[test]
    fn a_committee_outage_inside_the_window_disqualifies_the_pair() {
        let runs = vec![at(1_000_000, 1_000_000, 3_000_000)];
        let (keep, d) = select_with_outages(&runs, &[MemberOutage { at_ms: 1_002_000 }]);
        assert!(keep.is_empty(), "a member stall is not protocol latency");
        assert_eq!(d.committee_reconnected, 1);
    }

    #[test]
    fn an_outage_well_outside_the_window_is_irrelevant() {
        let runs = vec![at(1_000_000, 1_000_000, 3_000_000)];
        let (keep, d) = select_with_outages(&runs, &[MemberOutage { at_ms: 1_500_000 }]);
        assert_eq!(keep.len(), 1);
        assert_eq!(d.committee_reconnected, 0);
    }

    #[test]
    fn with_no_outage_data_nothing_changes() {
        let runs = vec![at(1_000_000, 1_000_000, 3_000_000)];
        assert_eq!(select_with_outages(&runs, &[]).0.len(), 1);
        assert_eq!(select(&runs).0.len(), 1);
    }

    fn run(was_second: bool, outcome: &str, completed: Option<u64>, reconnects: u32) -> UserRun {
        UserRun {
            kind: "user_run".into(),
            user_id: "aa".into(),
            peer_id: "bb".into(),
            pair_id: "cc".into(),
            submitted_like: true,
            outcome: outcome.into(),
            latency: Some(Latency {
                pair_hex: "cc".into(),
                role: "X".into(),
                was_second,
                submitted_wall_ms: 1,
                prepare_us: 500,
                second_submission_us: None,
                first_share_us: Some(1000),
                last_share_us: Some(1200),
                reconstruct_us: Some(1),
                completed_us: completed,
                shares_seen: 3,
                reconnects,
            }),
        }
    }

    #[test]
    fn only_the_second_submitter_is_measured() {
        let runs = vec![
            run(true, "match", Some(100), 0),
            run(false, "match", Some(999), 0),
        ];
        let (keep, d) = select(&runs);
        assert_eq!(keep.len(), 1);
        assert_eq!(keep[0].completed_us, Some(100));
        assert_eq!(d.first_submitter, 1);
    }

    #[test]
    fn a_reconnect_disqualifies_the_run() {
        let (keep, d) = select(&[run(true, "match", Some(100), 1)]);
        assert!(
            keep.is_empty(),
            "reconnect delay cannot be subtracted honestly"
        );
        assert_eq!(d.reconnected, 1);
    }

    #[test]
    fn an_inconsistent_reconstruction_disqualifies_the_run() {
        let (keep, d) = select(&[run(true, "inconsistent", Some(100), 0)]);
        assert!(keep.is_empty());
        assert_eq!(d.inconsistent, 1);
    }

    #[test]
    fn a_no_match_is_a_perfectly_good_measurement() {
        let (keep, _) = select(&[run(true, "no_match", Some(100), 0)]);
        assert_eq!(keep.len(), 1);
    }

    #[test]
    fn percentiles_report_observed_values() {
        let v: Vec<u64> = (1..=100).collect();
        assert_eq!(percentile(&v, 50.0), 50);
        assert_eq!(percentile(&v, 95.0), 95);
        assert_eq!(percentile(&v, 100.0), 100);
        assert!(v.contains(&percentile(&v, 37.0)));
    }

    #[test]
    fn percentiles_survive_tiny_samples() {
        assert_eq!(percentile(&[7], 95.0), 7);
        assert_eq!(percentile(&[], 50.0), 0);
    }

    #[test]
    fn stats_are_computed_over_the_kept_set_only() {
        let runs = vec![
            run(true, "match", Some(10), 0),
            run(true, "match", Some(20), 0),
            run(true, "match", Some(30), 0),
            run(false, "match", Some(9999), 0),
            run(true, "match", Some(9999), 2),
        ];
        let s = summarise(&runs);
        assert_eq!(s.kept, 3);
        assert_eq!(s.discarded.first_submitter, 1);
        assert_eq!(s.discarded.reconnected, 1);
        let c = s.completed_us.unwrap();
        assert_eq!((c.n, c.min, c.p50, c.max), (3, 10, 20, 30));
        assert!((c.mean - 20.0).abs() < 1e-9);
    }

    #[test]
    fn straggler_spread_is_last_minus_first() {
        let s = summarise(&[run(true, "match", Some(100), 0)]);
        assert_eq!(s.straggler_spread_us.unwrap().p50, 200);
    }

    #[test]
    fn csv_keeps_discarded_rows_and_says_why() {
        let runs = vec![
            run(true, "match", Some(10), 0),
            run(false, "match", Some(20), 0),
        ];
        let csv = to_csv(&runs);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3, "header plus both rows");
        assert!(lines[1].ends_with(",true"), "kept");
        assert!(
            lines[2].ends_with(",false"),
            "discarded but still auditable"
        );
        assert_eq!(lines[0].split(',').count(), lines[1].split(',').count());
    }

    #[test]
    fn reading_a_directory_ignores_non_user_lines() {
        let dir = std::env::temp_dir().join(format!("mmh{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("mixed.jsonl");
        std::fs::write(
            &p,
            format!(
                "{}\n{}\n{}\n\n",
                r#"{"kind":"member_ready","member":0}"#,
                serde_json::to_string(&run(true, "match", Some(10), 0)).unwrap(),
                r#"not json at all"#,
            ),
        )
        .unwrap();
        let runs = read_runs(&dir).unwrap();
        assert_eq!(runs.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
