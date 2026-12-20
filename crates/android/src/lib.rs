use anyhow::{anyhow, Result};
use jni::{
    objects::{JObject, JString, JValue},
    sys::jstring,
    JNIEnv,
};
use linkidrive_core::Drive;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};
use tokio::runtime::Runtime;

static APP: OnceLock<(Runtime, Drive)> = OnceLock::new();

fn invoke(env: &mut JNIEnv, receiver: JObject, op: &str, args: Value) -> Result<Value> {
    if op == "init" {
        if APP.get().is_none() {
            let dir = std::path::PathBuf::from(args["dir"].as_str().ok_or(anyhow!("DIR"))?);
            #[cfg(target_os = "android")]
            linkidrive_storage::init_android(
                &dir,
                linkidrive_crypto::Key::parse(args["key"].as_str().ok_or(anyhow!("KEY"))?)?,
            )?;
            let runtime = Runtime::new()?;
            let vm = env.get_java_vm()?;
            let target = env.new_global_ref(receiver)?;
            let emit = Arc::new(move |name: &str, data: Value| {
                if let Ok(mut e) = vm.attach_current_thread() {
                    let _ = e.with_local_frame(4, |e| -> jni::errors::Result<()> {
                        let event = e.new_string(json!([name, data]).to_string())?;
                        e.call_method(
                            &target,
                            "event",
                            "(Ljava/lang/String;)V",
                            &[JValue::Object(&event)],
                        )?;
                        Ok(())
                    });
                }
            });
            let drive = {
                let _guard = runtime.enter();
                Drive::new(
                    args["lib"].as_str().ok_or(anyhow!("LIB"))?.into(),
                    dir,
                    emit,
                )?
            };
            APP.set((runtime, drive)).map_err(|_| anyhow!("INIT"))?;
        }
        return Ok(Value::Null);
    }
    let (rt, drive) = APP.get().ok_or(anyhow!("INIT"))?;
    rt.block_on(drive.run(op, args))
}

#[no_mangle]
pub extern "system" fn Java_app_linki_drive_Bridge_request(
    mut env: JNIEnv,
    receiver: JObject,
    op: JString,
    args: JString,
) -> jstring {
    let result = (|| -> Result<Value> {
        let op: String = env.get_string(&op)?.into();
        let data: String = env.get_string(&args)?.into();
        invoke(&mut env, receiver, &op, serde_json::from_str(&data)?)
    })();
    let response = match result {
        Ok(v) => json!({"value":v}),
        Err(e) => json!({"error":e.to_string()}),
    };
    env.new_string(response.to_string())
        .map(|s| s.into_raw())
        .unwrap_or_default()
}
