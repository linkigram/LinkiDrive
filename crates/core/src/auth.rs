use super::*;
impl Drive {
    async fn parameters(&self, api_id: i32, hash: &str) -> Result<()> {
        let key = if let Some(s) = secret("database")? {
            s
        } else {
            let k = Key::generate().export();
            save_secret("database", &k)?;
            k
        };
        self.td.call(json!({"@type":"setTdlibParameters","api_id":api_id,"api_hash":hash,
 "database_directory":self.dir.join("session"),"files_directory":self.dir.join("cache"),
 "database_encryption_key":key,"use_file_database":true,"use_chat_info_database":true,
 "use_message_database":false,"use_secret_chats":false,"system_language_code":"en",
 "device_model":(if cfg!(target_os="android"){"LinkiDrive Android"}else{"LinkiDrive Desktop"}),"system_version":std::env::consts::OS,"application_version":env!("CARGO_PKG_VERSION")})).await?;
        let ws = !matches!(
            std::fs::read_to_string(self.dir.join("connection")).as_deref(),
            Ok("direct")
        );
        if self.td.configure_proxy(ws).await.is_err() {
            self.td.configure_proxy(false).await?;
            (self.emit)("warning", json!("PROXY_START"));
        }
        Ok(())
    }
    pub(super) async fn authorize(&self, op: &str, a: V) -> Result<V> {
        let auth = self.td.auth().borrow().clone();
        if op == "logout" {
            if let Ok(v) = self.current() {
                ensure!(!v.jobs.lock().unwrap().iter().any(|j| j.running), "BUSY");
                v.live.store(false, Ordering::Release)
            }
            self.vault.lock().unwrap().take();
            self.td.call(json!({"@type":"logOut"})).await?;
            return Ok(V::Null);
        }
        if op == "login" {
            let s = a["value"].as_str().unwrap_or_default();
            let req = match field(&a, "mode")? {
                "phone" => json!({"@type":"setAuthenticationPhoneNumber","phone_number":s}),
                "qr" => json!({"@type":"requestQrCodeAuthentication","other_user_ids":[]}),
                "code" => json!({"@type":"checkAuthenticationCode","code":s}),
                "resend" => json!({"@type":"resendAuthenticationCode"}),
                "email" => json!({"@type":"setAuthenticationEmailAddress","email_address":s}),
                "emailCode" => {
                    json!({"@type":"checkAuthenticationEmailCode","code":{"@type":"emailAddressAuthenticationCode","code":s}})
                }
                "password" => json!({"@type":"checkAuthenticationPassword","password":s}),
                _ => bail!("INPUT"),
            };
            self.td.call(req).await?;
            return Ok(V::Null);
        }
        let stage = match kind(&auth) {
            "authorizationStateWaitTdlibParameters" => {
                let Some((api_id, hash)) = crate::config::credentials() else {
                    return Ok(json!({"stage":"unconfigured"}));
                };
                self.parameters(api_id, hash).await?;
                "starting"
            }
            "authorizationStateWaitPhoneNumber" => "phone",
            "authorizationStateWaitCode" => "code",
            "authorizationStateWaitEmailAddress" => "email",
            "authorizationStateWaitEmailCode" => "emailCode",
            "authorizationStateWaitPassword" => "password",
            "authorizationStateWaitOtherDeviceConfirmation" => "qr",
            "authorizationStateReady" => return self.connect(op, a).await,
            "authorizationStateClosed" => "closed",
            "" | "authorizationStateLoggingOut" | "authorizationStateClosing" => "starting",
            _ => "unsupported",
        };
        Ok(
            json!({"stage":stage,"link":auth["link"],"resend":stage=="emailCode"||!auth["code_info"]["next_type"].is_null(),"wait":auth["code_info"]["timeout"]}),
        )
    }
    async fn connect(&self, op: &str, a: V) -> Result<V> {
        let me = self.td.call(json!({"@type":"getMe"})).await?;
        let uid = id(&me["id"])?;
        let profile = json!({"name":format!("{} {}",me["first_name"].as_str().unwrap_or_default(),me["last_name"].as_str().unwrap_or_default()).trim(),"premium":me["is_premium"]});
        let ready = json!({"stage":"ready","profile":profile});
        if self.current().is_ok() {
            return Ok(ready);
        }
        let found = self.discover(uid).await?;
        let new = found.is_none();
        let chat = match found {
            Some(n) => n,
            None if op == "create" => {
                let c=self.td.call(json!({"@type":"createNewSupergroupChat","title":"LinkiDrive","is_channel":true,"description":DESCRIPTION})).await?;
                id(&c["id"])?
            }
            _ => return Ok(json!({"stage":"create","profile":profile})),
        };
        let account = format!("vault-{uid}-{chat}");
        let key = if new {
            Key::generate()
        } else if op == "restore" {
            Key::parse(field(&a, "key")?)?
        } else if let Some(s) = secret(&account)? {
            Key::parse(&s)?
        } else {
            return Ok(json!({"stage":"restore","profile":profile}));
        };
        let dir = self.dir.join(&account);
        if new {
            save_secret(&account, &key.export())?
        }
        let v = Vault::open(
            self.td.clone(),
            chat,
            key,
            dir,
            self.emit.clone(),
            me["is_premium"] == true,
        )?;
        self.td
            .call(json!({"@type":"openChat","chat_id":chat}))
            .await?;
        if new {
            v.commit(Event::Init).await?
        } else {
            v.sync().await?
        }
        save_secret(&account, &v.key.export())?;
        save_secret(&format!("channel-{uid}"), &chat.to_string())?;
        *self.vault.lock().unwrap() = Some(v.clone());
        v.start();
        let td = self.td.clone();
        tokio::spawn(async move {
            let _=td.call(json!({"@type":"optimizeStorage","size":536870912,"ttl":604800,"count":-1,"immunity_delay":3600,"chat_limit":0})).await;
        });
        if new {
            return Ok(json!({"stage":"backup","profile":profile,"key":v.key.export()}));
        }
        Ok(ready)
    }
}
