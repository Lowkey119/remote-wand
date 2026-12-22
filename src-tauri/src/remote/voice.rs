//! 语音坞：hold-to-talk 的会话闸门 + 偏好 + 事件。
//!
//! 对齐 llm-switch 的语音坞外壳与事件口径（`remote://voice`），落地的是路 1
//! （系统转写）：语音键按下开麦、松手定稿、文本注入当前输入框；其余出口本机未核实，
//! 不画假开关。会话线程与按键读线程分开，松手只置停止位，收尾交给识别器。

use crate::remote::inject::{self, Injection};
use crate::remote::mapping;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    /// 系统转写（Mac 麦克风 + Apple Speech）。
    System,
    /// 语音键不做事。
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub route: Route,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            route: Route::System,
        }
    }
}

fn file() -> Option<std::path::PathBuf> {
    mapping::dir().map(|d| d.join("voice.json"))
}

pub fn load() -> Settings {
    let Some(path) = file() else {
        return Settings::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Settings>(&raw).ok())
        .unwrap_or_default()
}

fn save(s: &Settings) -> Result<(), String> {
    let path = file().ok_or("拿不到用户目录，存不了语音设置")?;
    mapping::atomic_write(
        &path,
        &serde_json::to_string_pretty(s).map_err(|e| e.to_string())?,
    )
}

#[derive(Default)]
pub struct VoiceChannel {
    settings: Mutex<Settings>,
    state: Mutex<&'static str>,
    note: Mutex<Option<String>>,
    last_text: Mutex<String>,
    stop: Mutex<Option<Arc<AtomicBool>>>,
}

impl VoiceChannel {
    pub fn new() -> Self {
        Self {
            settings: Mutex::new(load()),
            ..Default::default()
        }
    }

    pub fn snapshot(&self) -> serde_json::Value {
        json!({
            "state": *self.state.lock().expect("voice state poisoned"),
            "settings": *self.settings.lock().expect("voice settings poisoned"),
            "note": *self.note.lock().expect("voice note poisoned"),
            "text": *self.last_text.lock().expect("voice text poisoned"),
            "authorized": crate::remote::speech::authorized(),
        })
    }

    pub fn set_settings(&self, next: Settings) -> Result<Settings, String> {
        save(&next)?;
        *self.settings.lock().expect("voice settings poisoned") = next.clone();
        Ok(next)
    }

    /// 语音键按下：开一场识别。重复按下（连发/双设备）不另起一场。
    pub fn press(self: &Arc<Self>, app: AppHandle) {
        if self.settings.lock().expect("voice settings poisoned").route == Route::Off {
            return;
        }
        {
            let mut gate = self.stop.lock().expect("voice stop poisoned");
            if gate.is_some() {
                return;
            }
            *gate = Some(Arc::new(AtomicBool::new(false)));
        }
        *self.state.lock().expect("voice state poisoned") = "listening";
        *self.note.lock().expect("voice note poisoned") = None;
        self.emit(&app, json!({"state": "listening"}));

        let me = Arc::clone(self);
        let gate = self
            .stop
            .lock()
            .expect("voice stop poisoned")
            .clone()
            .expect("gate just set");
        std::thread::spawn(move || {
            let result = crate::remote::speech::run(
                Arc::clone(&gate),
                {
                    let me = Arc::clone(&me);
                    let app = app.clone();
                    move |text, final_| {
                        if final_ {
                            me.emit(&app, json!({"state": "injected", "text": text}));
                            let text = text.clone();
                            let target = app.clone();
                            let _ = app.clone().run_on_main_thread(move || {
                                inject::send(&target, Injection::Text(text))
                            });
                        } else {
                            me.emit(&app, json!({"partial": text}));
                        }
                    }
                },
                {
                    let app = app.clone();
                    move |level| {
                        let _ = app.emit("remote://voice", json!({"level": level}));
                    }
                },
            );
            match result {
                Ok(()) => {}
                Err(e) => me.emit(&app, json!({"state": "idle", "error": e})),
            }
            let mut g = me.stop.lock().expect("voice stop poisoned");
            if g.as_ref().is_some_and(|x| Arc::ptr_eq(x, &gate)) {
                *g = None;
                *me.state.lock().expect("voice state poisoned") = "idle";
            }
        });
    }

    /// 语音键松开：只置停止位，不抢着收尾（尾字要等识别器定稿）。
    pub fn release(&self) {
        if let Some(gate) = self.stop.lock().expect("voice stop poisoned").as_ref() {
            gate.store(true, Ordering::SeqCst);
        }
        *self.state.lock().expect("voice state poisoned") = "transcribing";
    }

    fn emit(&self, app: &AppHandle, mut payload: serde_json::Value) {
        if let Some(obj) = payload.as_object_mut() {
            if let Some(e) = obj.remove("error") {
                let text = e.as_str().unwrap_or("语音失败").to_string();
                *self.note.lock().expect("voice note poisoned") = Some(text.clone());
                obj.insert("error".into(), json!(text));
            }
            if let Some(text) = obj.get("text").and_then(|t| t.as_str()) {
                *self.last_text.lock().expect("voice text poisoned") = text.to_string();
            }
            if obj.contains_key("state") {
                obj.insert(
                    "state".into(),
                    json!(*self.state.lock().expect("voice state poisoned")),
                );
            }
        }
        let _ = app.emit("remote://voice", payload);
    }
}
