//! The systems under test behind one interface.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use perfcache::{Client, ClientConfig};

use crate::resp::{Reply, Resp};

/// Simulated application instances for perfcache, each with its own L1.
pub(crate) const INSTANCES: usize = 4;

pub(crate) enum Target {
    /// perfcache: several clients, each an application instance with an L1.
    Perfcache {
        clients: Vec<Client>,
        metrics_addr: String,
    },
    /// Redis, Valkey or Dragonfly over RESP, one connection per instance.
    Resp { connections: Vec<Resp> },
}

pub(crate) type BoxError = Box<dyn std::error::Error + Send + Sync>;

impl Target {
    /// Connects to `name` at `host`. `l1_bytes` sizes each perfcache L1 and `ttl`
    /// is perfcache's client TTL.
    pub(crate) async fn connect(
        name: &str,
        host: &str,
        l1_bytes: u64,
        ttl: Option<Duration>,
    ) -> Result<Self, BoxError> {
        if name == "perfcache" {
            let mut clients = Vec::new();
            for _ in 0..INSTANCES {
                let config = ClientConfig {
                    l1_capacity: l1_bytes,
                    time_to_live: ttl,
                    request_timeout: Duration::from_secs(5),
                    ..ClientConfig::new(format!("{host}:7470"))
                };
                let client = Client::start(config);
                if !client.wait_connected(Duration::from_secs(10)).await {
                    return Err(format!("cannot connect to perfcache at {host}:7470").into());
                }
                clients.push(client);
            }
            return Ok(Self::Perfcache {
                clients,
                metrics_addr: format!("{host}:7471"),
            });
        }
        let mut connections = Vec::new();
        for _ in 0..INSTANCES {
            connections.push(Resp::connect(&format!("{host}:6379")).await?);
        }
        Ok(Self::Resp { connections })
    }

    /// Whether `key` is answered in process, without the network: perfcache's
    /// synchronous L1 lookup. The RESP targets have no in-process cache.
    pub(crate) fn cached(&self, instance: usize, key: &[u8]) -> bool {
        match self {
            Self::Perfcache { clients, .. } => clients[instance % INSTANCES].cached(key).is_some(),
            Self::Resp { .. } => false,
        }
    }

    pub(crate) async fn get(
        &self,
        instance: usize,
        key: &[u8],
    ) -> Result<Option<Vec<u8>>, BoxError> {
        match self {
            Self::Perfcache { clients, .. } => Ok(clients[instance % INSTANCES]
                .get(key)
                .await?
                .map(|v| v.to_vec())),
            Self::Resp { connections } => match connections[instance % INSTANCES]
                .command(&[b"GET", key])
                .await?
            {
                Reply::Bulk(value) => Ok(Some(value)),
                Reply::Nil => Ok(None),
                other => Err(format!("unexpected GET reply {other:?}").into()),
            },
        }
    }

    pub(crate) async fn set(
        &self,
        instance: usize,
        key: &[u8],
        value: Vec<u8>,
        ttl: Option<Duration>,
    ) -> Result<(), BoxError> {
        match self {
            Self::Perfcache { clients, .. } => {
                clients[instance % INSTANCES].set(key, value, ttl).await?;
            }
            Self::Resp { connections } => {
                let connection = &connections[instance % INSTANCES];
                match ttl {
                    Some(ttl) => {
                        let ms = u64::try_from(ttl.as_millis())
                            .unwrap_or(u64::MAX)
                            .max(1)
                            .to_string();
                        connection
                            .command(&[b"SET", key, &value, b"PX", ms.as_bytes()])
                            .await?;
                    }
                    None => {
                        connection.command(&[b"SET", key, &value]).await?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Reads a key, loading it from a simulated data source on a miss: perfcache
    /// with `get_or_load`, the others with plain cache-aside. Counts loads in `calls`.
    pub(crate) async fn read_through(
        &self,
        instance: usize,
        key: &[u8],
        load_time: Duration,
        ttl: Duration,
        calls: &Arc<AtomicUsize>,
    ) -> Result<(), BoxError> {
        if let Self::Perfcache { clients, .. } = self {
            let calls = calls.clone();
            let load = move |_key| async move {
                calls.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(load_time).await;
                Ok::<_, std::io::Error>(vec![b'h'; 200])
            };
            clients[instance % INSTANCES].get_or_load(key, load).await?;
            return Ok(());
        }
        if self.get(instance, key).await?.is_none() {
            calls.fetch_add(1, Ordering::Relaxed);
            tokio::time::sleep(load_time).await;
            self.set(instance, key, vec![b'h'; 200], Some(ttl)).await?;
        }
        Ok(())
    }

    /// Bytes of cache memory in use as the target reports it. perfcache counts every
    /// instance's L1 plus the server's accounted L2.
    pub(crate) async fn memory_used(&self) -> Result<u64, BoxError> {
        match self {
            Self::Perfcache {
                clients,
                metrics_addr,
            } => {
                let l1: u64 = clients.iter().map(Client::l1_weighted_size).sum();
                Ok(l1 + perfcache_metric(metrics_addr, "perfcache_memory_bytes").await?)
            }
            Self::Resp { connections } => {
                let Reply::Bulk(info) = connections[0]
                    .command(&[&b"INFO"[..], &b"memory"[..]])
                    .await?
                else {
                    return Err("INFO memory did not return text".into());
                };
                String::from_utf8_lossy(&info)
                    .lines()
                    .find_map(|line| line.strip_prefix("used_memory:")?.trim().parse().ok())
                    .ok_or_else(|| "INFO memory has no used_memory".into())
            }
        }
    }
}

async fn perfcache_metric(addr: &str, name: &str) -> Result<u64, BoxError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await?;
    stream.write_all(b"GET /metrics HTTP/1.0\r\n\r\n").await?;
    let mut body = String::new();
    stream.read_to_string(&mut body).await?;
    body.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(' ')?.parse().ok())
        .ok_or_else(|| format!("no {name} in /metrics").into())
}
