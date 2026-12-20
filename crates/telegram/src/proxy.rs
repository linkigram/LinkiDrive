use super::*;
use std::time::Instant;
use tg_ws_proxy_rs::{config::Config, server::run_with_listen};
use tokio::{
    sync::oneshot,
    time::{timeout, Duration},
};
use uuid::Uuid;

const NAME: &str = "LinkiDrive TG WS";
pub(super) struct Bridge {
    _stop: oneshot::Sender<()>,
    port: u16,
    secret: String,
}

impl Bridge {
    async fn start(per_dc: bool) -> Result<Self> {
        let secret = format!("dd{}", Uuid::new_v4().simple());
        let mut cfg = Config::try_from_cli_line(&format!(
            "--host 127.0.0.1 --port 0 --secret {secret} --quiet --pool-size 0 --no-outbound-proxy"
        ))
        .map_err(|_| anyhow!("PROXY_CONFIG"))?;
        // Never expose a second listener or use external relay lists.
        cfg.socks_enabled = false;
        cfg.transparent = false;
        cfg.default_domains = false;
        cfg.skip_tls_verify = false;
        cfg.cf_domains.clear();
        cfg.cf_worker_domains.clear();
        cfg.mtproto_proxies.clear();
        cfg.fronting_domain = None;
        cfg.log_file = None;
        cfg.check = false;
        cfg.print_links = false;
        cfg.max_connections = Some(64);
        if per_dc {
            cfg.dc_ip = tg_ws_proxy_rs::config::default_dc_ips()
                .into_iter()
                .filter(|(dc, _)| (1..=5).contains(dc))
                .collect();
        }
        let (stop, closed) = oneshot::channel();
        let (started, ready) = oneshot::channel();
        tokio::spawn(async move {
            let _ = run_with_listen(
                cfg,
                async {
                    let _ = closed.await;
                },
                move |info| {
                    let _ = started.send(info.addr);
                },
            )
            .await;
        });
        let addr = timeout(Duration::from_secs(5), ready)
            .await
            .map_err(|_| anyhow!("PROXY_TIMEOUT"))?
            .map_err(|_| anyhow!("PROXY_START"))?;
        ensure!(addr.ip().is_loopback() && addr.port() != 0, "PROXY_BIND");
        Ok(Self {
            _stop: stop,
            port: addr.port(),
            secret,
        })
    }
}

#[derive(Default)]
pub(super) struct Route {
    bridge: Option<Bridge>,
    last_reset: Option<Instant>,
    per_dc: bool,
}

impl Td {
    pub async fn proxy_enabled(&self) -> bool {
        self.0.route.lock().await.bridge.is_some()
    }
    pub async fn configure_proxy(&self, enabled: bool) -> Result<()> {
        let mut route = self.0.route.lock().await;
        self.install_proxy(&mut route.bridge, enabled, false)
            .await?;
        route.last_reset = None;
        route.per_dc = false;
        Ok(())
    }
    // A failed media cluster can affect several simultaneous transfers.
    // Reconnect only once for a burst and keep the chosen proxy mode.
    pub async fn recover_cluster(&self) -> Result<()> {
        let mut route = self.0.route.lock().await;
        if route
            .last_reset
            .is_some_and(|t| t.elapsed() < Duration::from_secs(10))
        {
            return Ok(());
        }
        if route.bridge.is_some() {
            let alternate = !route.per_dc;
            self.install_proxy(&mut route.bridge, true, alternate)
                .await?;
            route.per_dc = alternate;
        } else {
            self.call(json!({"@type":"setNetworkType","type":{"@type":"networkTypeNone"}}))
                .await?;
            self.call(json!({"@type":"setNetworkType","type":{"@type":"networkTypeOther"}}))
                .await?;
        }
        route.last_reset = Some(Instant::now());
        Ok(())
    }
    async fn install_proxy(
        &self,
        running: &mut Option<Bridge>,
        enabled: bool,
        per_dc: bool,
    ) -> Result<()> {
        let list = self.call(json!({"@type":"getProxies"})).await?;
        let old = list["proxies"]
            .as_array()
            .and_then(|entries| entries.iter().find(|p| p["comment"] == NAME));
        if !enabled {
            if let Some(p) = old {
                self.call(json!({"@type":"removeProxy","proxy_id":p["id"]}))
                    .await?;
            }
            running.take();
            return Ok(());
        }
        let bridge = Bridge::start(per_dc).await?;
        let mut req = json!({"@type":"addProxy","enable":true,"comment":NAME,
            "proxy":{"@type":"proxy","server":"127.0.0.1","port":bridge.port,
                "type":{"@type":"proxyTypeMtproto","secret":bridge.secret}}});
        if let Some(p) = old {
            req["@type"] = json!("editProxy");
            req["proxy_id"] = p["id"].clone();
        }
        self.call(req).await?;
        *running = Some(bridge);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn loopback_only_and_shutdown() -> Result<()> {
        for per_dc in [false, true] {
            verify_bridge(per_dc).await?;
        }
        Ok(())
    }
    async fn verify_bridge(per_dc: bool) -> Result<()> {
        let bridge = Bridge::start(per_dc).await?;
        let address = ("127.0.0.1", bridge.port);
        drop(tokio::net::TcpStream::connect(address).await?);
        drop(bridge);
        timeout(Duration::from_secs(3), async {
            while tokio::net::TcpStream::connect(address).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await?;
        Ok(())
    }
}
