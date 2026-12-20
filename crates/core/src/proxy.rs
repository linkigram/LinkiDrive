use super::*;
use tg_ws_proxy_rs::{config::Config, server::run_with_listen};
use tokio::{
    sync::oneshot,
    time::{timeout, Duration},
};

const NAME: &str = "LinkiDrive TG WS";
pub(super) struct Bridge {
    _stop: oneshot::Sender<()>,
    port: u16,
    secret: String,
}

impl Bridge {
    async fn start() -> Result<Self> {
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

impl Drive {
    pub(super) async fn configure_proxy(&self, enabled: bool) -> Result<()> {
        let mut running = self.bridge.lock().await;
        let list = self.td.call(json!({"@type":"getProxies"})).await?;
        let old = list["proxies"]
            .as_array()
            .and_then(|entries| entries.iter().find(|p| p["comment"] == NAME));
        if !enabled {
            if let Some(p) = old {
                self.td
                    .call(json!({"@type":"removeProxy","proxy_id":p["id"]}))
                    .await?;
            }
            running.take();
            return Ok(());
        }
        let bridge = Bridge::start().await?;
        let mut req = json!({"@type":"addProxy","enable":true,"comment":NAME,
            "proxy":{"@type":"proxy","server":"127.0.0.1","port":bridge.port,
                "type":{"@type":"proxyTypeMtproto","secret":bridge.secret}}});
        if let Some(p) = old {
            req["@type"] = json!("editProxy");
            req["proxy_id"] = p["id"].clone();
        }
        self.td.call(req).await?;
        *running = Some(bridge);
        Ok(())
    }
    pub(super) async fn proxy_mode(&self, args: V) -> Result<V> {
        if let Some(enabled) = args["enabled"].as_bool() {
            self.configure_proxy(enabled).await?;
            std::fs::write(
                self.dir.join("connection"),
                if enabled { "ws" } else { "direct" },
            )?;
        }
        Ok(json!(self.bridge.lock().await.is_some()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn loopback_only_and_shutdown() -> Result<()> {
        let bridge = Bridge::start().await?;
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
