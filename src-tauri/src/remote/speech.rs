//! 语音路 1（Apple Speech）：按住说话 → Mac 麦克风 → 流式转写 → 定稿文本。
//!
//! 口径与 llm-switch 的路 1 一致（只读参考）：端侧识别优先、partial 实时回显、
//! 定稿文本回到调用方；识别器/麦克风授权分别等待并给可执行的错误文案。
//! objc2 对象不是 Send，整场会话在专用线程里创建、跑完、收尾。

#![allow(unsafe_code)]

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_avf_audio::{AVAudioEngine, AVAudioPCMBuffer, AVAudioTime};
use objc2_foundation::{NSError, NSLocale};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const AUTH_WAIT: Duration = Duration::from_secs(60);
const FINAL_WAIT: Duration = Duration::from_secs(2);
const TAP_FRAMES: u32 = 4096;
const POLL: Duration = Duration::from_millis(50);

struct Session {
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
    done: Arc<AtomicBool>,
    err: Arc<Mutex<Option<String>>>,
}

fn start_session(
    on_text: impl Fn(String, bool) + Send + Sync + 'static,
) -> Result<Session, String> {
    let recognizer = unsafe {
        SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &NSLocale::currentLocale())
    }
    .ok_or("当前系统语言不支持语音识别")?;
    if unsafe { !recognizer.isAvailable() } {
        return Err("系统语音识别当前不可用（检查网络与「听写」设置）".into());
    }
    let request = unsafe { SFSpeechAudioBufferRecognitionRequest::new() };
    unsafe {
        request.setShouldReportPartialResults(true);
        if recognizer.supportsOnDeviceRecognition() {
            request.setRequiresOnDeviceRecognition(true);
        }
    }
    let done = Arc::new(AtomicBool::new(false));
    let err = Arc::new(Mutex::new(None));
    let done2 = done.clone();
    let err2 = err.clone();
    let result = RcBlock::new(
        move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| unsafe {
            if let Some(r) = result.as_ref() {
                let text = r.bestTranscription().formattedString().to_string();
                let final_ = r.isFinal();
                if !text.trim().is_empty() {
                    on_text(text, final_);
                }
                if final_ {
                    done2.store(true, Ordering::SeqCst);
                }
            }
            if let Some(e) = error.as_ref() {
                *err2.lock().expect("speech err poisoned") =
                    Some(e.localizedDescription().to_string());
                done2.store(true, Ordering::SeqCst);
            }
        },
    );
    let task = unsafe { recognizer.recognitionTaskWithRequest_resultHandler(&request, &result) };
    Ok(Session {
        request,
        task,
        done,
        err,
    })
}

fn finish(s: &Session) -> Result<(), String> {
    let deadline = Instant::now() + FINAL_WAIT;
    while !s.done.load(Ordering::SeqCst) && Instant::now() < deadline {
        thread::sleep(POLL);
    }
    unsafe { s.task.cancel() };
    s.err
        .lock()
        .expect("speech err poisoned")
        .take()
        .map_or(Ok(()), Err)
}

fn ensure_authorized() -> Result<(), String> {
    let status = unsafe { SFSpeechRecognizer::authorizationStatus() };
    if status == SFSpeechRecognizerAuthorizationStatus::Authorized {
        return Ok(());
    }
    if status != SFSpeechRecognizerAuthorizationStatus::NotDetermined {
        return Err("语音识别未授权（系统设置 → 隐私与安全性 → 语音识别）".into());
    }
    let (tx, rx) = mpsc::channel();
    unsafe {
        SFSpeechRecognizer::requestAuthorization(&RcBlock::new(move |s| {
            let _ = tx.send(s);
        }));
    }
    let status = rx
        .recv_timeout(AUTH_WAIT)
        .map_err(|_| "语音识别授权等待超时（60 秒）".to_string())?;
    if status == SFSpeechRecognizerAuthorizationStatus::Authorized {
        Ok(())
    } else {
        Err("语音识别未授权（系统设置 → 隐私与安全性 → 语音识别）".into())
    }
}

/// 跑一场按住说话的识别；`stop` 置位即松手，`on_level` 报当前帧的 RMS（0…1）。
pub fn run(
    stop: Arc<AtomicBool>,
    on_text: impl Fn(String, bool) + Send + Sync + 'static,
    on_level: impl Fn(f32) + Send + Sync + 'static,
) -> Result<(), String> {
    ensure_authorized()?;
    let s = start_session(on_text)?;
    let engine = unsafe { AVAudioEngine::new() };
    let input = unsafe { engine.inputNode() };
    let format = unsafe { input.outputFormatForBus(0) };
    let req = s.request.clone();
    let tap = RcBlock::new(
        move |buf: NonNull<AVAudioPCMBuffer>, _when: NonNull<AVAudioTime>| unsafe {
            let b = buf.as_ref();
            req.appendAudioPCMBuffer(b);
            // 实时线程只做一次有界的平方和，够画波形；不在这里做任何 IPC。
            let chans = b.floatChannelData();
            if !chans.is_null() {
                let data = chans.read();
                let n = b.frameLength() as usize;
                let cap = n.clamp(1, 1024);
                let mut sum = 0f32;
                for i in 0..cap {
                    let v = *data.as_ptr().add(i);
                    sum += v * v;
                }
                let rms = (sum / cap as f32).sqrt();
                on_level(rms.min(1.0));
            }
        },
    );
    unsafe {
        input.installTapOnBus_bufferSize_format_block(
            0,
            TAP_FRAMES,
            Some(&format),
            RcBlock::as_ptr(&tap),
        );
    }
    if let Err(e) = unsafe { engine.startAndReturnError() } {
        unsafe { input.removeTapOnBus(0) };
        return Err(format!("音频采集启动失败：{e}"));
    }
    while !stop.load(Ordering::SeqCst) && !s.done.load(Ordering::SeqCst) {
        thread::sleep(POLL);
    }
    unsafe {
        engine.stop();
        input.removeTapOnBus(0);
        s.request.endAudio();
    }
    finish(&s)
}

/// 供设置页判断「本机语音识别能不能用」（不弹授权窗，只看已授权状态）。
pub fn authorized() -> bool {
    (unsafe { SFSpeechRecognizer::authorizationStatus() })
        == SFSpeechRecognizerAuthorizationStatus::Authorized
}
