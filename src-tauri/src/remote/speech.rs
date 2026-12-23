//! 语音路 1（Apple Speech）：按住说话 → Mac 麦克风 → 流式转写 → 定稿文本。
//!
//! 口径与 llm-switch 的路 1 一致（只读参考）：端侧识别优先、partial 实时回显、
//! 定稿文本回到调用方；识别器/麦克风授权分别等待并给可执行的错误文案。
//! objc2 对象不是 Send，整场会话在专用线程里创建、跑完、收尾。
//!
//! S25b 补 [`run_piped`]：外部 PCM 管道（16 kHz i16 mono，ATVV 解码后的设备麦音频）。
//! ATVV 机型用户对着遥控器说话，Mac 麦听不到，必须把设备音频直灌识别器
//! （源仓 2026-11-21 拍板口径）。

#![allow(unsafe_code)]

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_avf_audio::{
    AVAudioCommonFormat, AVAudioEngine, AVAudioFormat, AVAudioPCMBuffer, AVAudioTime,
};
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
/// 管道路的设备音频采样率（ATVV 协商值，caps 缺省口径一致）。
const PIPED_RATE: f64 = 16_000.0;
/// 管道兜底静默窗：发送端已停且超过它没新样本才收尾（比尾包窗 300 ms 宽）。
const PIPE_GUARD: Duration = Duration::from_millis(400);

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

/// 路 1（设备音频管道，S25b）：外部 16 kHz i16 mono PCM 直灌识别器。
///
/// `rx` 收一段段解码后的 PCM（ATVV 会话松手后还会推 ~300 ms 尾包，发送端排空才
/// drop，所以以「通道断开」为音频结束信号，不能一见 stop 就收——尾音会丢）。
/// `stop` 只作兜底闸门：发送端已停且无积压时提前收尾。
pub fn run_piped(
    stop: Arc<AtomicBool>,
    rx: mpsc::Receiver<Vec<i16>>,
    on_text: impl Fn(String, bool) + Send + Sync + 'static,
) -> Result<(), String> {
    ensure_authorized()?;
    let s = start_session(on_text)?;
    let format = unsafe {
        AVAudioFormat::initWithCommonFormat_sampleRate_channels_interleaved(
            AVAudioFormat::alloc(),
            AVAudioCommonFormat::PCMFormatInt16,
            PIPED_RATE,
            1,
            true,
        )
    }
    .ok_or("无法建立 16 kHz 单声道 PCM 格式")?;
    let mut last_chunk = Instant::now();
    loop {
        match rx.recv_timeout(POLL) {
            Ok(chunk) => {
                last_chunk = Instant::now();
                append_pcm(&s.request, &format, &chunk);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // 兜底闸门：发送端已停且 400 ms 没有新样本（尾包窗 300 ms 早过）
                // 才收尾；正常路径靠通道断开，尾音一个不丢。
                if stop.load(Ordering::SeqCst) && last_chunk.elapsed() > PIPE_GUARD {
                    break;
                }
            }
        }
        if s.done.load(Ordering::SeqCst) {
            break;
        }
    }
    unsafe { s.request.endAudio() };
    finish(&s)
}

/// 把 i16 PCM 拷进 `AVAudioPCMBuffer` 喂给识别请求（Speech 内部会按需重采样）。
fn append_pcm(
    request: &SFSpeechAudioBufferRecognitionRequest,
    format: &AVAudioFormat,
    pcm: &[i16],
) {
    if pcm.is_empty() {
        return;
    }
    // 16-bit PCM 一帧一样本，frameCapacity 直接给样本数。
    let Some(buf) = (unsafe {
        AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(
            AVAudioPCMBuffer::alloc(),
            format,
            pcm.len() as u32,
        )
    }) else {
        return;
    };
    let chans = unsafe { buf.int16ChannelData() };
    if chans.is_null() {
        return;
    }
    unsafe {
        // 单声道交织：通道指针数组第一个元素即整段样本。
        let dst = chans.read().as_ptr();
        std::ptr::copy_nonoverlapping(pcm.as_ptr(), dst, pcm.len());
        buf.setFrameLength(pcm.len() as u32);
        request.appendAudioPCMBuffer(&buf);
    }
}
