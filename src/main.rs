//! merged-mining-reader — 1OF1 Research
//!
//! Reads Bitcoin blocks from a public data endpoint (mempool.space by
//! default) and the Rootstock tip from a public Rootstock node, then
//! derives, per pool named in the coinbase, what share of the window's
//! Bitcoin blocks carried Rootstock merged-mining work.
//!
//! The Rootstock marker is the byte string "RSK" placed by merge-mining
//! pools inside the Bitcoin coinbase transaction — in the coinbase input
//! script or in an OP_RETURN output (current form: "RSKBLOCK:" followed
//! by a Rootstock block hash). Pool naming comes from the readable text
//! of the same coinbase input script. Every figure in the report is
//! derived from bytes read during the run; no third-party share table
//! is used.

use std::collections::BTreeMap;
use std::env;
use std::thread;
use std::time::Duration;

const BTC_API_DEFAULT: &str = "https://mempool.space/api";
const RSK_RPC_DEFAULT: &str = "https://public-node.rsk.co";
const MARKER: &[u8] = b"RSK";
const NOT_NAMED: &str = "not named";

/// Recognisable coinbase names, checked in order against the lowercased
/// readable text of the coinbase input script. The display name is what
/// the report prints.
const POOLS: &[(&str, &str)] = &[
    ("foundry", "Foundry USA"),
    ("antpool", "AntPool"),
    ("f2pool", "F2Pool"),
    ("viabtc", "ViaBTC"),
    ("spider", "SpiderPool"),
    ("marathon", "MARA"),
    ("mara", "MARA"),
    ("luxor", "Luxor"),
    ("braiins", "Braiins Pool"),
    ("slush", "Braiins Pool"),
    ("binance", "Binance Pool"),
    ("okex", "OKX Pool"),
    ("okx", "OKX Pool"),
    ("secpool", "SecPool"),
    ("sbi crypto", "SBI Crypto"),
    ("sbicrypto", "SBI Crypto"),
    ("ocean", "OCEAN"),
    ("whitepool", "WhitePool"),
    ("emcd", "EMCD"),
    ("poolin", "Poolin"),
    ("btc.com", "BTC.com"),
    ("nicehash", "NiceHash"),
    ("kanopool", "KanoPool"),
    ("kano", "KanoPool"),
    ("ckpool", "CKPool"),
    ("p2pool", "P2Pool"),
    ("ultimus", "Ultimus"),
    ("titan", "Titan Crypto"),
    ("sigmapool", "SigmaPool"),
    ("sigma", "SigmaPool"),
    ("carbon negative", "Carbon Negative"),
    ("huobi", "Huobi Pool"),
    ("kucoin", "KuCoin Pool"),
];

struct Args {
    blocks: usize,
    from_height: Option<u64>,
    btc_api: String,
    rsk_rpc: String,
    workers: usize,
}

fn parse_args() -> Args {
    let mut a = Args {
        blocks: 144,
        from_height: None,
        btc_api: BTC_API_DEFAULT.to_string(),
        rsk_rpc: RSK_RPC_DEFAULT.to_string(),
        workers: 4,
    };
    let argv: Vec<String> = env::args().collect();
    let mut i = 1;
    while i < argv.len() {
        match argv[i].as_str() {
            "--blocks" => {
                i += 1;
                a.blocks = argv.get(i).and_then(|v| v.parse().ok()).unwrap_or(a.blocks);
            }
            "--from-height" => {
                i += 1;
                a.from_height = argv.get(i).and_then(|v| v.parse().ok());
            }
            "--btc-api" => {
                i += 1;
                if let Some(v) = argv.get(i) {
                    a.btc_api = v.trim_end_matches('/').to_string();
                }
            }
            "--rsk-rpc" => {
                i += 1;
                if let Some(v) = argv.get(i) {
                    a.rsk_rpc = v.clone();
                }
            }
            "--workers" => {
                i += 1;
                a.workers = argv
                    .get(i)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(a.workers)
                    .max(1);
            }
            "--help" | "-h" => {
                println!("Usage: merged-mining-reader [--blocks N] [--from-height H] [--btc-api URL] [--rsk-rpc URL] [--workers N]");
                std::process::exit(0);
            }
            other => {
                eprintln!("unknown argument: {other} (try --help)");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    a
}

fn client() -> reqwest::blocking::Client {
    let mut builder = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("merged-mining-reader/0.1 (1OF1 Research)");
    // Honour the standard proxy variables explicitly. Some routes carry
    // the proxy address with its sign-in inside the variable's URL, and
    // an explicit proxy setting carries that form reliably.
    for var in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        if let Ok(p) = env::var(var) {
            if !p.is_empty() {
                if let Ok(proxy) = reqwest::Proxy::all(&p) {
                    builder = builder.proxy(proxy);
                }
                break;
            }
        }
    }
    builder.build().expect("http client")
}

/// GET a URL and parse the body as JSON, with retries — public endpoints
/// through shared routes drop reads from time to time, and a dropped read
/// is retried before it is counted as unread.
fn get_json(c: &reqwest::blocking::Client, url: &str) -> Option<serde_json::Value> {
    for attempt in 0..4 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(600 * attempt as u64));
        }
        match c.get(url).send() {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(v) = resp.json::<serde_json::Value>() {
                    return Some(v);
                }
            }
            _ => continue,
        }
    }
    None
}

fn post_json(
    c: &reqwest::blocking::Client,
    url: &str,
    body: serde_json::Value,
) -> Option<serde_json::Value> {
    for attempt in 0..4 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(600 * attempt as u64));
        }
        match c.post(url).json(&body).send() {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(v) = resp.json::<serde_json::Value>() {
                    return Some(v);
                }
            }
            _ => continue,
        }
    }
    None
}

fn hex_bytes(s: &str) -> Vec<u8> {
    let s = s.strip_prefix("0x").unwrap_or(s);
    (0..s.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Render bytes as text: printable characters kept, the rest dropped to
/// line breaks, so name matching and marker context read plainly.
fn readable(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if (0x20..=0x7e).contains(&b) {
                b as char
            } else {
                '\n'
            }
        })
        .collect()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|w| w == needle)
}

fn identify_pool(coinbase_text_lower: &str) -> String {
    for (needle, name) in POOLS {
        if coinbase_text_lower.contains(needle) {
            return name.to_string();
        }
    }
    NOT_NAMED.to_string()
}

struct CoinbaseRead {
    pool: String,
    has_marker: bool,
}

/// Read one block's coinbase transaction: pool name from the input
/// script text, Rootstock marker from the input script or any output
/// script of the same transaction.
fn read_coinbase(c: &reqwest::blocking::Client, api: &str, block_id: &str) -> Option<CoinbaseRead> {
    let url = format!("{api}/block/{block_id}/txs");
    let v = get_json(c, &url)?;
    let tx = v.as_array()?.first()?.clone();
    let vin0 = tx.get("vin")?.as_array()?.first()?.clone();
    let coinbase_hex = vin0
        .get("scriptsig")
        .or_else(|| vin0.get("coinbase"))?
        .as_str()?
        .to_string();
    let coinbase = hex_bytes(&coinbase_hex);
    let mut haystack = coinbase.clone();
    if let Some(vouts) = tx.get("vout").and_then(|x| x.as_array()) {
        for out in vouts {
            if let Some(spk) = out.get("scriptpubkey").and_then(|x| x.as_str()) {
                haystack.extend_from_slice(&hex_bytes(spk));
            }
        }
    }
    let text = readable(&coinbase).to_lowercase();
    Some(CoinbaseRead {
        pool: identify_pool(&text),
        has_marker: contains(&haystack, MARKER),
    })
}

/// Page down from the tip and collect (height, block id) pairs.
fn block_index(
    c: &reqwest::blocking::Client,
    api: &str,
    tip: u64,
    want: usize,
) -> Vec<(u64, String)> {
    let mut by_height: BTreeMap<u64, String> = BTreeMap::new();
    let mut cursor = tip;
    loop {
        let url = format!("{api}/blocks/{cursor}");
        let page = match get_json(c, &url) {
            Some(v) => v,
            None => break,
        };
        let arr = match page.as_array() {
            Some(a) => a.clone(),
            None => break,
        };
        if arr.is_empty() {
            break;
        }
        let mut lowest: Option<u64> = None;
        for b in &arr {
            if let (Some(h), Some(id)) = (
                b.get("height").and_then(|x| x.as_u64()),
                b.get("id").and_then(|x| x.as_str()),
            ) {
                by_height.insert(h, id.to_string());
                lowest = Some(match lowest {
                    Some(l) => l.min(h),
                    None => h,
                });
            }
        }
        if by_height.len() >= want {
            break;
        }
        match lowest {
            Some(l) if l > 0 => cursor = l - 1,
            _ => break,
        }
    }
    let mut out: Vec<(u64, String)> = by_height.into_iter().collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.truncate(want);
    out
}

fn rsk_tip(c: &reqwest::blocking::Client, rpc: &str) -> Option<u64> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "eth_blockNumber",
        "params": [],
        "id": 1
    });
    let v = post_json(c, rpc, body)?;
    let hex = v.get("result")?.as_str()?;
    u64::from_str_radix(hex.trim_start_matches("0x"), 16).ok()
}

fn pct(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 * 100.0 / whole as f64
    }
}

fn main() {
    let args = parse_args();
    let boot = client();

    let tip = match args.from_height {
        Some(h) => h,
        None => {
            let url = format!("{}/blocks/tip/height", args.btc_api);
            match get_json(&boot, &url).and_then(|v| v.as_u64()) {
                Some(h) => h,
                None => {
                    eprintln!("could not read the Bitcoin tip height from {}", args.btc_api);
                    std::process::exit(1);
                }
            }
        }
    };

    let index = block_index(&boot, &args.btc_api, tip, args.blocks);
    if index.is_empty() {
        eprintln!("no blocks could be listed from {}", args.btc_api);
        std::process::exit(1);
    }
    let hi = index.first().unwrap().0;
    let lo = index.last().unwrap().0;

    // Read coinbases in parallel chunks; each worker owns its client.
    let workers = args.workers.min(index.len()).max(1);
    let mut chunks: Vec<Vec<(u64, String)>> = vec![Vec::new(); workers];
    for (i, item) in index.iter().enumerate() {
        chunks[i % workers].push(item.clone());
    }
    let results: Vec<(u64, Option<CoinbaseRead>)> = thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in chunks {
            let api = args.btc_api.clone();
            handles.push(scope.spawn(move || {
                let c = client();
                chunk
                    .iter()
                    .map(|(h, id)| (*h, read_coinbase(&c, &api, id)))
                    .collect::<Vec<_>>()
            }));
        }
        let mut all = Vec::new();
        for h in handles {
            all.extend(h.join().expect("worker thread"));
        }
        all
    });

    let rsk = rsk_tip(&boot, &args.rsk_rpc);

    let read_ok: Vec<&CoinbaseRead> = results.iter().filter_map(|(_, r)| r.as_ref()).collect();
    let read_count = read_ok.len();
    let unread = results.len() - read_count;
    let tagged_total = read_ok.iter().filter(|r| r.has_marker).count();

    // pool -> (blocks, with marker)
    let mut per_pool: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for r in &read_ok {
        let e = per_pool.entry(r.pool.clone()).or_insert((0, 0));
        e.0 += 1;
        if r.has_marker {
            e.1 += 1;
        }
    }
    let mut rows: Vec<(String, usize, usize)> = per_pool.into_iter().map(|(k, (b, t))| (k, b, t)).collect();
    rows.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)).then(a.0.cmp(&b.0)));

    println!("Merged-Mining Reader");
    println!("1OF1 Research");
    println!();
    println!(
        "Window: Bitcoin heights {hi} down to {lo} — {} in the window, {read_count} read in full{}.",
        results.len(),
        if unread > 0 {
            format!(", {unread} unread after retries")
        } else {
            String::new()
        }
    );
    match rsk {
        Some(r) => println!(
            "Rootstock tip at read time: {r} (context only — every share below is derived from the Bitcoin reads alone)."
        ),
        None => println!(
            "Rootstock tip at read time: not read this run (the shares below rest on the Bitcoin reads alone)."
        ),
    }
    println!();
    println!(
        "Blocks carrying the Rootstock merged-mining marker: {tagged_total} of {read_count} ({:.1}%).",
        pct(tagged_total, read_count)
    );
    println!();
    println!("Per pool, as named in the coinbase:");
    println!(
        "{:<16} {:>7} {:>12} {:>16} {:>13}",
        "pool", "blocks", "with marker", "share of merged", "own merged"
    );
    for (name, blocks, tagged) in &rows {
        println!(
            "{:<16} {:>7} {:>12} {:>15.1}% {:>12.1}%",
            name,
            blocks,
            tagged,
            pct(*tagged, tagged_total),
            pct(*tagged, *blocks)
        );
    }
    println!();
    println!("How to read this:");
    println!("- \"share of merged\" is a pool's slice of the window's marker-carrying blocks.");
    println!("- \"own merged\" is the share of the pool's own blocks that carried the marker.");
    println!("- A pool is named only when its coinbase carries a recognisable name; the rest");
    println!("  group under \"not named\", so a named pool's share is a floor for that pool.");
    println!();
    println!("Limits:");
    println!("- A block count over one window is a noisy stand-in for computing power. Shares");
    println!("  move from window to window; longer windows smooth the noise.");
    println!("- The marker search looks for the byte string RSK inside the coinbase");
    println!("  transaction — its input script or an OP_RETURN output. A pool merge-mining");
    println!("  Rootstock in a form this search cannot see would be missed.");
    println!("- A marker in a coinbase proves the block was built on a template that included");
    println!("  Rootstock work. It says nothing about how the Rootstock fees were divided.");
    println!("- Pool naming follows the text the pool wrote into its own coinbase. A pool can");
    println!("  write any name, or none, and some coinbases name more than one service; the");
    println!("  first recognisable name in the reader's table is the one counted.");
    println!("- Reads come from public endpoints (a Bitcoin data endpoint and a public");
    println!("  Rootstock node). Figures are derived from the returned bytes during the run;");
    println!("  no third-party share table is used.");
}
