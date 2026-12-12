//! Two clients share one L2 server: a write through one removes the other's stale copy.
//!
//! Needs a running `perfcache-server` at `PERFCACHE_SERVER` (default 127.0.0.1:7470).

use std::sync::Arc;
use std::time::Duration;

use perfcache::{Client, ClientConfig};

fn text(value: Option<Arc<[u8]>>) -> String {
    value.map_or_else(
        || "nothing".to_owned(),
        |v| String::from_utf8_lossy(&v).into_owned(),
    )
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = std::env::var("PERFCACHE_SERVER").unwrap_or_else(|_| "127.0.0.1:7470".to_owned());
    let a = Client::start(ClientConfig::new(server.clone()));
    let b = Client::start(ClientConfig::new(server));
    for client in [&a, &b] {
        if !client.wait_connected(Duration::from_secs(2)).await {
            return Err("no perfcache-server reachable at PERFCACHE_SERVER".into());
        }
    }

    a.set(b"greeting", &b"hello"[..], None).await?;
    println!(
        "B reads {} (from L2, now in B's L1)",
        text(b.get(b"greeting").await?)
    );
    println!("B reads {} (from L1)", text(b.get(b"greeting").await?));
    a.set(b"greeting", &b"bonjour"[..], None).await?;
    tokio::time::sleep(Duration::from_millis(5)).await;
    println!(
        "B reads {} after A's write",
        text(b.get(b"greeting").await?)
    );

    let load = |key: Arc<[u8]>| async move {
        Ok::<_, std::io::Error>(
            format!("profile of {}", String::from_utf8_lossy(&key)).into_bytes(),
        )
    };
    let profile = b.get_or_load(b"user:7", load).await?;
    println!(
        "B loaded {}; A now reads {}",
        text(Some(profile)),
        text(a.get(b"user:7").await?)
    );
    println!("{:?}", b.metrics());
    Ok(())
}
