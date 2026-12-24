//! Ferry for Android. Kotlin talks to it in JSON: `start` with a sink that hears events, `call`
//! with a command, `stop`. One device runs per process.
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jstring;
use jni::{JNIEnv, JavaVM};
use rf_nearby::{Config, Nearby, NearbyListener, NetStatus, Offer, Peer, SpeedResult, TransferResult, Visibility};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

static NEAR: Mutex<Option<Arc<Nearby>>> = Mutex::new(None);

fn near() -> Option<Arc<Nearby>> {
    NEAR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn peer(p: &Peer) -> Value {
    json!({"id": p.id, "name": p.name, "os": p.os, "trusted": p.trusted})
}

fn offer(kind: &str, o: &Offer) -> Value {
    json!({"ev": kind, "id": o.id, "transfer": o.transfer, "fromId": o.from_id, "from": o.from_name, "trusted": o.trusted,
        "names": o.names, "files": o.file_count, "bytes": o.total_bytes})
}

/// Turns every event into JSON and hands it on.
struct Ear<F: Fn(String) + Send + Sync>(F);

impl<F: Fn(String) + Send + Sync> NearbyListener for Ear<F> {
    fn peers_changed(&self, _: Vec<Peer>) {
        (self.0)(json!({"ev": "peers"}).to_string());
    }
    fn offer(&self, o: Offer) {
        (self.0)(offer("offer", &o).to_string());
    }
    fn receiving(&self, o: Offer) {
        (self.0)(offer("receiving", &o).to_string());
    }
    fn progress(&self, t: u64, done: u64, total: u64) {
        (self.0)(json!({"ev": "progress", "transfer": t, "done": done, "total": total}).to_string());
    }
    fn finished(&self, t: u64, r: TransferResult) {
        (self.0)(json!({"ev": "finished", "transfer": t, "ok": r.ok, "cancelled": r.cancelled, "error": r.error.unwrap_or_default(), "paths": r.paths}).to_string());
    }
    fn pairing_code(&self, peer: String, code: String) {
        (self.0)(json!({"ev": "code", "peer": peer, "code": code}).to_string());
    }
    fn paired(&self, peer: String, ok: bool) {
        (self.0)(json!({"ev": "paired", "peer": peer, "ok": ok}).to_string());
    }
    fn visibility_changed(&self, _: Visibility) {
        (self.0)(json!({"ev": "peers"}).to_string());
    }
    fn speed_measured(&self, _: String, _: SpeedResult) {}
    fn status(&self, s: NetStatus) {
        let trouble = match s {
            NetStatus::Ready => String::new(),
            NetStatus::DiscoveryUnavailable { reason } => reason,
        };
        (self.0)(json!({"ev": "status", "trouble": trouble}).to_string());
    }
}

fn start(config: &str, tell: impl Fn(String) + Send + Sync + 'static) -> Result<Arc<Nearby>, String> {
    let c: Value = serde_json::from_str(config).map_err(|e| e.to_string())?;
    let s = |k: &str| c[k].as_str().unwrap_or("").to_string();
    let make = |port| Config {
        name: s("name"),
        os: "android".into(),
        state_dir: s("state"),
        inbox: s("inbox"),
        auto_accept_trusted: c["auto"].as_bool().unwrap_or(false),
        port,
        discovery: !c["test"].as_bool().unwrap_or(false),
        everyone_minutes: 10,
        local_only: c["test"].as_bool().unwrap_or(false),
    };
    let port = c["port"].as_u64().unwrap_or(0) as u16;
    let ear: Arc<dyn NearbyListener> = Arc::new(Ear(tell));
    // another app may have the usual port
    Nearby::start(make(port), ear.clone()).or_else(|_| Nearby::start(make(0), ear)).map_err(|e| e.to_string())
}

/// Runs one command; the answer has `error` when it failed.
fn call(n: &Nearby, command: &str) -> Value {
    let Ok(c) = serde_json::from_str::<Value>(command) else { return json!({"error": "not a command"}) };
    let s = |k: &str| c[k].as_str().unwrap_or("").to_string();
    let id = |k: &str| c[k].as_u64().unwrap_or(0);
    let paths = || c["paths"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string)).collect::<Vec<_>>();
    let done = |r: Result<(), rf_nearby::NearbyError>| r.map_or_else(|e| json!({"error": e.to_string()}), |()| json!({}));
    let sent = |r: Result<u64, rf_nearby::NearbyError>| r.map_or_else(|e| json!({"error": e.to_string()}), |t| json!({"transfer": t}));
    match c["do"].as_str().unwrap_or("") {
        "state" => json!({
            "peers": n.peers().iter().map(peer).collect::<Vec<_>>(),
            "trusted": n.trusted().iter().map(peer).collect::<Vec<_>>(),
            "everyone": n.visibility() == Visibility::Everyone,
            "port": n.port(),
        }),
        "everyone" => {
            n.set_visibility(if c["on"].as_bool().unwrap_or(false) { Visibility::Everyone } else { Visibility::Trusted });
            json!({})
        }
        "refresh" => {
            n.refresh();
            json!({})
        }
        "send" => sent(n.send(s("peer"), paths())),
        "sendTo" => sent(n.send_to_address(s("address"), paths())),
        "accept" => {
            n.accept(id("id"), s("dest"));
            json!({})
        }
        "reject" => {
            n.reject(id("id"));
            json!({})
        }
        "pair" => done(n.pair(s("peer"))),
        "confirm" => {
            n.confirm_pairing(s("peer"), c["ok"].as_bool().unwrap_or(false));
            json!({})
        }
        "forget" => done(n.forget(s("peer"))),
        "cancel" => {
            n.cancel(id("transfer"));
            json!({})
        }
        _ => json!({"error": "unknown command"}),
    }
}

// ---- JNI

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn back(env: &JNIEnv, s: &str) -> jstring {
    env.new_string(s).map_or(std::ptr::null_mut(), JString::into_raw)
}

fn sink(vm: JavaVM, to: GlobalRef) -> impl Fn(String) + Send + Sync {
    move |event| {
        let Ok(mut env) = vm.attach_current_thread_as_daemon() else { return };
        // these threads never return to Java, so nothing else would free the string
        let r = env.with_local_frame(4, |env| -> jni::errors::Result<()> {
            let s = env.new_string(event)?;
            env.call_method(&to, "onEvent", "(Ljava/lang/String;)V", &[JValue::Object(&s)])?;
            Ok(())
        });
        if r.is_err() {
            let _ = env.exception_clear();
        }
    }
}

/// `null`, or why it did not start.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hafij_harborfiles_FerryNative_start(mut env: JNIEnv, _: JClass, config: JString, to: JObject) -> jstring {
    if near().is_some() {
        return std::ptr::null_mut();
    }
    let config = text(&mut env, &config);
    let (Ok(vm), Ok(to)) = (env.get_java_vm(), env.new_global_ref(to)) else { return back(&env, "no Java VM") };
    match start(&config, sink(vm, to)) {
        Ok(n) => {
            *NEAR.lock().unwrap_or_else(|e| e.into_inner()) = Some(n);
            std::ptr::null_mut()
        }
        Err(e) => back(&env, &e),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hafij_harborfiles_FerryNative_call(mut env: JNIEnv, _: JClass, command: JString) -> jstring {
    let c = text(&mut env, &command);
    let r = near().map_or(json!({"error": "Ferry is off"}), |n| call(&n, &c));
    back(&env, &r.to_string())
}

/// Waits up to two seconds for running transfers to end.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hafij_harborfiles_FerryNative_stop(_: JNIEnv, _: JClass) {
    let n = NEAR.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(n) = n {
        n.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    fn device(dir: &std::path::Path, name: &str) -> (Arc<Nearby>, Receiver<Value>) {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let c = json!({"name": name, "state": dir.join(name).join("state"), "inbox": dir.join(name).join("inbox"), "test": true});
        let n = start(&c.to_string(), move |e| drop(tx.lock().unwrap().send(serde_json::from_str(&e).unwrap()))).unwrap();
        (n, rx)
    }

    fn wait(rx: &Receiver<Value>, ev: &str) -> Value {
        loop {
            let e = rx.recv_timeout(Duration::from_secs(20)).expect(ev);
            if e["ev"] == ev {
                return e;
            }
        }
    }

    #[test]
    fn a_file_goes_over_with_json_alone() {
        let t = tempfile::tempdir().unwrap();
        let ((a, on_a), (b, on_b)) = (device(t.path(), "a"), device(t.path(), "b"));
        std::fs::write(t.path().join("ünï 1.txt"), "hello").unwrap();
        call(&b, r#"{"do":"everyone","on":true}"#);
        let port = call(&b, r#"{"do":"state"}"#)["port"].as_u64().unwrap();
        let send = json!({"do": "sendTo", "address": format!("127.0.0.1:{port}"), "paths": [t.path().join("ünï 1.txt")]});
        assert!(call(&a, &send.to_string())["transfer"].as_u64().is_some());
        let o = wait(&on_b, "offer");
        assert_eq!((o["from"].as_str(), o["files"].as_u64(), o["bytes"].as_u64()), (Some("a"), Some(1), Some(5)));
        let dest = t.path().join("got");
        std::fs::create_dir(&dest).unwrap();
        call(&b, &json!({"do": "accept", "id": o["id"], "dest": dest}).to_string());
        assert_eq!(wait(&on_b, "finished")["ok"], true);
        assert_eq!(wait(&on_a, "finished")["ok"], true);
        assert_eq!(std::fs::read_to_string(dest.join("ünï 1.txt")).unwrap(), "hello");
        assert_eq!(call(&a, r#"{"do":"nonsense"}"#)["error"], "unknown command");
        a.stop();
        b.stop();
    }
}
