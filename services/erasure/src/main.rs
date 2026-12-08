// spec: REQ-PRIVACY-0RVD
use kurzhaar_erasure::{config::Settings, is_hash, render, run, succeeded, Request};
use tokio::io::AsyncReadExt;

const USAGE: &str = "usage: kurzhaar-erase --site SITE_ID --actor NAME [--dry-run] [--hash HASH]
  The identify id is read from standard input (one value, as the site sent it), unless --hash
  gives the 32 character hash. Settings come from KURZHAAR_ERASE_* variables; see deploy/README.md.";

fn usage(message: &str) -> ! {
    eprintln!("{message}\n{USAGE}");
    std::process::exit(2);
}

#[tokio::main]
async fn main() {
    let (mut site, mut actor, mut hash, mut dry_run) = (None, None, None, false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--site" => site = args.next(),
            "--actor" => actor = args.next(),
            "--hash" => hash = args.next(),
            "--dry-run" => dry_run = true,
            "--version" => {
                println!("kurzhaar-erase {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return;
            }
            // Nothing here takes the id, so an unknown argument is never echoed.
            _ => usage("unknown argument"),
        }
    }
    let site = site
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| usage("--site is required"));
    let actor = actor
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| usage("--actor is required"));
    if let Some(h) = &hash {
        if !is_hash(h) {
            usage("--hash must be 32 lowercase hexadecimal characters");
        }
    }
    let settings =
        Settings::load(|k| std::env::var(k).ok(), hash.is_none()).unwrap_or_else(|e| usage(&e));

    let (hashes, keys_tried) = match hash {
        Some(h) => (vec![h], 0),
        None => {
            let mut text = String::new();
            if tokio::io::stdin().read_to_string(&mut text).await.is_err() {
                usage("the id on standard input is not valid UTF-8");
            }
            // Only the line break that ends the input goes; the id is used as sent.
            let id = text.strip_suffix('\n').unwrap_or(&text);
            let id = id.strip_suffix('\r').unwrap_or(id);
            if id.is_empty() {
                usage("no id on standard input");
            }
            let mut hashes: Vec<String> = settings
                .keys
                .iter()
                .filter_map(|k| k.hash(&site, id))
                .collect();
            hashes.dedup();
            (hashes, settings.keys.len())
        }
    };
    let request = Request {
        site,
        hashes,
        actor,
        dry_run,
        keys_tried,
    };
    match run(&settings, &request).await {
        Ok(entry) => {
            print!("{}", render(&entry));
            if !succeeded(&entry) {
                std::process::exit(1);
            }
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
