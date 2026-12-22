//! ATVV（Google《Voice over BLE》公开规范 v1.0）协议层——纯逻辑、无 cfg、无 FFI，
//! `cargo test` 默认全测（真机链路在 voice/ble 侧接，本文件只认字节）。
//!
//! 口径对齐 llm-switch `atvv.rs`（只读参考）：协议事实（UUID、操作码、帧形状）来自
//! Google 公开规范与其真机台账；实现按本仓结构自写，mSBC-over-HID 通道源仓登记了但
//! 没有任何档案在用，本仓同样不引入（要用时再评）。
//!
//! 三特征分工：
//! - `ab5e0002` 命令（写 GET_CAPS、MIC_OPEN/CLOSE/EXTEND）
//! - `ab5e0003` 音频（ADPCM 帧通知）
//! - `ab5e0004` 状态（语音键请求开麦、流起止、解码器重同步）
//!
//! 逐设备差异一律走档案（`profile::AtvvSpec`）：GET_CAPS 请求模板、帧长、nibble 序、
//! 松键是否主动 CLOSE 都是档案字段——本文件里出现「某型号」就是缺陷。

use serde::Serialize;

/// ATVV 主服务（小米与 Google 系共用同一只）。
pub const SERVICE: &str = "AB5E0001-5A21-4F05-BC7D-AF01F617B664";
/// 命令特征（写）。
pub const CH_SEND: &str = "AB5E0002-5A21-4F05-BC7D-AF01F617B664";
/// 音频数据特征（通知）。
pub const CH_AUDIO: &str = "AB5E0003-5A21-4F05-BC7D-AF01F617B664";
/// 状态/控制特征（通知）。
pub const CH_STATUS: &str = "AB5E0004-5A21-4F05-BC7D-AF01F617B664";

// 主机 → 设备命令。
const CMD_MIC_OPEN: u8 = 0x0C;
const CMD_MIC_CLOSE: u8 = 0x0D;
const CMD_MIC_EXTEND: u8 = 0x0E;
// 设备 → 主机控制消息（ab5e0004）。
const EVT_REQUEST_OPEN: u8 = 0x08;
const EVT_STREAM_START: u8 = 0x04;
const EVT_STREAM_STOP: u8 = 0x00;
const EVT_ADPCM_RESYNC: u8 = 0x0A;
const RSP_CAPABILITIES: u8 = 0x0B;

/// IMA/DVI ADPCM 步长表（标准 89 项，全行业同一张）。
static STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

/// GET_CAPS 响应（`0B` 打头，多字节字段大端）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// 大端版本号，v1.0 = `0x0100`。
    pub version: u16,
    /// 设备支持的 codec 位图；`& 0x02` = 16 kHz，否则 8 kHz。
    pub codecs: u16,
    /// 设备声明的帧长（字节）；0 = 未声明，调用方回退档案值。
    pub frame_bytes: u16,
}

impl Capabilities {
    /// 解析 GET_CAPS 响应；魔数不对或长度不足返回 None（不猜）。
    pub fn parse(b: &[u8]) -> Option<Self> {
        if b.first() != Some(&RSP_CAPABILITIES) || b.len() < 7 {
            return None;
        }
        Some(Self {
            version: u16::from_be_bytes([b[1], b[2]]),
            codecs: u16::from_be_bytes([b[3], b[4]]),
            frame_bytes: u16::from_be_bytes([b[5], b[6]]),
        })
    }

    /// 协商出的采样率（codec 位图决定；不做「只收 16k」硬门禁，档案与设备说了算）。
    pub fn sample_rate(&self) -> u32 {
        if self.codecs & 0x02 != 0 {
            16_000
        } else {
            8_000
        }
    }

    /// v≥0x0100 才支持 MIC_EXTEND 保活。
    pub fn supports_extend(&self) -> bool {
        self.version >= 0x0100
    }
}

/// MIC_OPEN：v1.0 起 codec 可省，v0.4 必须带上（字节序发错会被设备拒）。
pub fn mic_open(codec: Option<u16>) -> Vec<u8> {
    let mut v = vec![CMD_MIC_OPEN, 0x00];
    if let Some(c) = codec {
        v.extend_from_slice(&c.to_be_bytes());
    }
    v
}

/// MIC_CLOSE <sessionID>。
pub fn mic_close(session: u8) -> Vec<u8> {
    vec![CMD_MIC_CLOSE, session]
}

/// MIC_EXTEND <sessionID>（仅 v≥0x0100；静默保活、不打断流）。
pub fn mic_extend(session: u8) -> Vec<u8> {
    vec![CMD_MIC_EXTEND, session]
}

/// 设备侧 ab5e0004 控制消息。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// 设备主动请求开麦（语音键按下）。
    RequestOpen,
    /// 音频流开始，带会话号。
    StreamStart { session: u8 },
    /// 音频流停止（松开或设备侧超时）。
    StreamStop,
    /// ADPCM 解码器重同步（丢帧后设备把当前状态推过来）。
    Resync { predictor: i16, step_index: usize },
}

/// 解析 ab5e0004 通知；认不出的一律 None（固件杂音不得当成事件）。
pub fn parse_control(b: &[u8]) -> Option<Control> {
    match *b.first()? {
        EVT_REQUEST_OPEN => Some(Control::RequestOpen),
        EVT_STREAM_START => Some(Control::StreamStart {
            session: *b.get(3).unwrap_or(&0),
        }),
        EVT_STREAM_STOP => Some(Control::StreamStop),
        EVT_ADPCM_RESYNC if b.len() >= 7 => Some(Control::Resync {
            predictor: i16::from_le_bytes([b[4], b[5]]),
            step_index: usize::from(b[6] % 89),
        }),
        _ => None,
    }
}

/// IMA/DVI ADPCM 解码器（4:1，单声道）。
///
/// nibble 序按档案翻转（RC001/RC003 高半字节在前）——解反了整段是噪声，不能省。
#[derive(Clone, Debug)]
pub struct AdpcmDecoder {
    predictor: i16,
    step_index: usize,
}

impl Default for AdpcmDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl AdpcmDecoder {
    pub fn new() -> Self {
        Self {
            predictor: 0,
            step_index: 0,
        }
    }

    /// 设备侧重同步（0x0A）：把解码器状态钉回设备那一侧的真值。
    pub fn resync(&mut self, predictor: i16, step_index: usize) {
        self.predictor = predictor;
        self.step_index = step_index.min(88);
    }

    pub fn state(&self) -> (i16, usize) {
        (self.predictor, self.step_index)
    }

    /// 解一帧 ADPCM → PCM 样本。
    ///
    /// `low_nibble_first` 由档案给定（RC001/RC003 高半字节在前）——解反了整段是噪声。
    /// shortcut: 只支持无头帧——已登记档案（小米两代）全是无头 + 0x0A 重同步纠状态；
    /// 将来若有档案要逐帧 DVI 状态头（前 4 字节 predictor/step），再扩帧头形状。
    pub fn decode(&mut self, frame: &[u8], low_nibble_first: bool) -> Vec<i16> {
        let mut out = Vec::with_capacity(frame.len() * 2);
        for byte in frame {
            let (first, second) = if low_nibble_first {
                (byte & 0x0F, byte >> 4)
            } else {
                (byte >> 4, byte & 0x0F)
            };
            out.push(self.step(first));
            out.push(self.step(second));
        }
        out
    }

    /// 单个 4 bit 码 → 一个样本（标准 IMA 递推）。
    fn step(&mut self, code: u8) -> i16 {
        let step = STEP_TABLE[self.step_index.min(88)];
        let mut diff = step >> 3;
        if code & 4 != 0 {
            diff += step;
        }
        if code & 2 != 0 {
            diff += step >> 1;
        }
        if code & 1 != 0 {
            diff += step >> 2;
        }
        if code & 8 != 0 {
            diff = -diff;
        }
        let next = (i32::from(self.predictor) + diff).clamp(i16::MIN as i32, i16::MAX as i32);
        self.predictor = next as i16;
        // 步长索引走标准 indexTable：幅度位（低 3 位）<4 降一档，≥4 按幅度升档。
        let mag = code & 7;
        let delta = if mag < 4 { -1 } else { 2 * i32::from(mag - 3) };
        self.step_index = (self.step_index as i32 + delta).clamp(0, 88) as usize;
        self.predictor
    }
}

/// BLE 通知可能把一帧拆成多包（MTU 没谈大时 20 字节一包），按档案帧长切帧。
#[derive(Default)]
pub struct FrameAccumulator {
    size: usize,
    buf: Vec<u8>,
}

impl FrameAccumulator {
    pub fn new(size: usize) -> Self {
        Self {
            size: size.max(1),
            buf: Vec::new(),
        }
    }

    /// 协商出真实帧长后改档（GET_CAPS 声明优先于档案兜底值）。
    pub fn set_size(&mut self, size: usize) {
        self.size = size.max(1);
    }

    /// 喂一包通知，吐出凑齐的整帧；不足一帧的留在缓冲里。
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Vec<u8>> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while self.buf.len() >= self.size {
            out.push(self.buf.drain(..self.size).collect());
        }
        out
    }

    /// 会话收尾：取走不足一帧的尾巴（排空语义，尾音不得静默丢）。
    pub fn take_partial(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.buf)
    }
}

/// 三点平滑 `(a + 2b + c) >> 2`（首尾沿用原值，不引入边界毛刺）：
/// 灌出口（转写管道/声卡）前统一过一遍，压 ADPCM 台阶噪声。
pub fn smooth(pcm: &[i16]) -> Vec<i16> {
    if pcm.len() < 3 {
        return pcm.to_vec();
    }
    let mut out = Vec::with_capacity(pcm.len());
    out.push(pcm[0]);
    for w in pcm.windows(3) {
        out.push(((i32::from(w[0]) + 2 * i32::from(w[1]) + i32::from(w[2])) >> 2) as i16);
    }
    out.push(pcm[pcm.len() - 1]);
    out
}

/// 用户音量 `0…1000%`（1000% ≈ +20 dB），在输出出口统一缩放并削顶。
/// 不作用在解码层——那是完整性度量的基准，动了指标就假了。
pub fn apply_gain(pcm: &[i16], percent: u16) -> Vec<i16> {
    if percent == 100 {
        return pcm.to_vec();
    }
    pcm.iter()
        .map(|s| {
            (i32::from(*s) * i32::from(percent) / 100).clamp(i16::MIN as i32, i16::MAX as i32)
                as i16
        })
        .collect()
}

/// 完整性度量：实收样本 ÷ 应收样本（按协商采样率算，不写死 16k）。
#[derive(Clone, Debug)]
pub struct Integrity {
    rate: u32,
    pub frames: u64,
    pub samples: u64,
    pub ms: u64,
}

impl Integrity {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate.max(1),
            frames: 0,
            samples: 0,
            ms: 0,
        }
    }

    pub fn push(&mut self, frame_samples: usize) {
        self.frames += 1;
        self.samples += frame_samples as u64;
    }

    /// 会话时长（松手时刻定稿），coverage 的分母。
    pub fn set_duration(&mut self, ms: u64) {
        self.ms = ms;
    }

    /// 覆盖率百分比；时长未知返回 None（不编数字）。
    pub fn coverage(&self) -> Option<f64> {
        if self.ms == 0 {
            return None;
        }
        let expected = self.ms * u64::from(self.rate) / 1000;
        if expected == 0 {
            return None;
        }
        Some(self.samples as f64 / expected as f64 * 100.0)
    }
}

/// 输入电平（0..1）：RMS 再开一次平方根，静音 0、满幅 1。
/// 线性 RMS 的话语音在波形上几乎不动（语音 RMS 天然偏低），平方根既单调又让小声看得出在动。
pub fn level(pcm: &[i16]) -> f64 {
    if pcm.is_empty() {
        return 0.0;
    }
    let mean_sq = pcm
        .iter()
        .map(|s| {
            let s = *s as f64 / 32768.0;
            s * s
        })
        .sum::<f64>()
        / pcm.len() as f64;
    mean_sq.sqrt().sqrt()
}

/// 线性重采样：路 2 灌进声卡时把协商采样率（8k/16k）变到输出设备默认采样率。
pub fn resample(pcm: &[i16], from: u32, to: u32) -> Vec<i16> {
    if from == 0 || to == 0 || from == to || pcm.is_empty() {
        return pcm.to_vec();
    }
    let ratio = f64::from(from) / f64::from(to);
    let out_len = ((pcm.len() as f64) / ratio).round() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let i0 = pos.floor() as usize;
        let frac = pos - i0 as f64;
        let a = f64::from(pcm[i0.min(pcm.len() - 1)]);
        let b = f64::from(pcm[(i0 + 1).min(pcm.len() - 1)]);
        out.push((a + (b - a) * frac).round().clamp(-32768.0, 32767.0) as i16);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_parse_follows_big_endian_and_rejects_garbage() {
        // 0B + version 0x0100 + codecs 0x0002（16k）+ frame_bytes 0x0078（120）。
        let good = [0x0B, 0x01, 0x00, 0x00, 0x02, 0x00, 0x78];
        let c = Capabilities::parse(&good).expect("应能解析");
        assert_eq!(c.version, 0x0100);
        assert_eq!(c.sample_rate(), 16_000);
        assert!(c.supports_extend());
        assert_eq!(c.frame_bytes, 120);
        // v0.4 + 无 16k 位 → 8k、不支持 EXTEND。
        let old = [0x0B, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00];
        let c = Capabilities::parse(&old).unwrap();
        assert_eq!(c.sample_rate(), 8_000);
        assert!(!c.supports_extend());
        assert!(
            Capabilities::parse(&[0x09, 0x01, 0x00]).is_none(),
            "魔数不对"
        );
        assert!(Capabilities::parse(&[0x0B, 0x01]).is_none(), "长度不足");
    }

    #[test]
    fn control_messages_parse_or_reject() {
        assert_eq!(
            parse_control(&[EVT_REQUEST_OPEN]),
            Some(Control::RequestOpen)
        );
        assert_eq!(
            parse_control(&[0x04, 0x00, 0x00, 0x02]),
            Some(Control::StreamStart { session: 2 })
        );
        assert_eq!(parse_control(&[EVT_STREAM_STOP]), Some(Control::StreamStop));
        // Resync：predictor 小端在 [4..6]，step 在 [6] 且对 89 取模。
        let r = parse_control(&[0x0A, 0, 0, 0, 0x34, 0x12, 0x60]).unwrap();
        assert_eq!(
            r,
            Control::Resync {
                predictor: 0x1234,
                step_index: 96 % 89
            }
        );
        assert!(parse_control(&[]).is_none(), "空包不是事件");
        assert!(parse_control(&[0xEE]).is_none(), "固件杂音不得当成事件");
        assert!(
            parse_control(&[EVT_ADPCM_RESYNC, 0, 0, 0, 1]).is_none(),
            "Resync 长度不足"
        );
    }

    #[test]
    fn commands_carry_codec_and_session() {
        assert_eq!(mic_open(None), vec![0x0C, 0x00]);
        assert_eq!(mic_open(Some(0x0102)), vec![0x0C, 0x00, 0x01, 0x02]);
        assert_eq!(mic_close(3), vec![0x0D, 0x03]);
        assert_eq!(mic_extend(3), vec![0x0E, 0x03]);
    }

    #[test]
    fn adpcm_decode_is_deterministic_bounded_and_nibble_order_matters() {
        let frame = [0xABu8; 8];
        let mut hi = AdpcmDecoder::new();
        let mut lo = AdpcmDecoder::new();
        let a = hi.decode(&frame, false);
        let b = lo.decode(&frame, true);
        assert_eq!(a.len(), 16, "1 字节出 2 个样本");
        assert_ne!(a, b, "nibble 序解反了整段不同——档案必须给对");
        assert!(a
            .iter()
            .chain(b.iter())
            .all(|s| (-32768..=32767).contains(s)));
        // 满幅连喂不炸：predictor 钳在 i16 边界内。
        let mut d = AdpcmDecoder::new();
        for _ in 0..500 {
            d.decode(&[0xFF; 40], false);
            d.decode(&[0x00; 40], false);
        }
        let (p, s) = d.state();
        assert!(p.unsigned_abs() <= 32768 && s <= 88);
    }

    #[test]
    fn resync_pins_decoder_state() {
        let mut d = AdpcmDecoder::new();
        d.decode(&[0x55; 10], false);
        d.resync(-1000, 200); // step 对 89 取模封顶
        let (p, s) = d.state();
        assert_eq!((p, s), (-1000, 88));
    }

    #[test]
    fn accumulator_cuts_exact_frames_and_drains_tail() {
        let mut acc = FrameAccumulator::new(4);
        assert!(acc.push(&[1, 2]).is_empty(), "不足一帧留在缓冲");
        let frames = acc.push(&[3, 4, 5, 6, 7]);
        assert_eq!(frames, vec![vec![1, 2, 3, 4]], "跨包拼出整帧");
        assert_eq!(acc.take_partial(), vec![5, 6, 7], "收尾排空，尾音不静默丢");
        // 尾巴排空后再改档：新帧长从零缓冲起算。
        acc.set_size(2);
        assert_eq!(acc.push(&[9, 9, 9]), vec![vec![9, 9]], "改档后按新帧长切");
        assert_eq!(acc.take_partial(), vec![9]);
        // size 下限保护：0 不允许（否则死循环切帧）。
        let mut z = FrameAccumulator::new(0);
        assert_eq!(z.push(&[1, 2]), vec![vec![1], vec![2]]);
    }

    #[test]
    fn gain_scales_and_clips_but_never_touches_decoder_metrics() {
        let pcm = [1000i16, -1000, 30000];
        assert_eq!(apply_gain(&pcm, 100), pcm.to_vec(), "100% 原样");
        let doubled = apply_gain(&pcm, 200);
        assert_eq!(doubled[0], 2000);
        assert_eq!(doubled[2], i16::MAX, "削顶");
        let half = apply_gain(&pcm, 50);
        assert_eq!(half[0], 500);
        assert_eq!(half[1], -500);
    }

    #[test]
    fn integrity_coverage_needs_duration_and_rate() {
        let mut it = Integrity::new(16_000);
        assert_eq!(it.coverage(), None, "时长未知不编数字");
        it.push(160); // 10ms @16k
        it.set_duration(10);
        assert!((it.coverage().unwrap() - 100.0).abs() < 0.01);
        it.push(160);
        assert!(it.coverage().unwrap() > 100.0, "超收如实报");
        assert_eq!(it.frames, 2);
        assert_eq!(it.samples, 320);
    }

    #[test]
    fn smooth_matches_three_point_formula() {
        assert_eq!(smooth(&[]), Vec::<i16>::new());
        assert_eq!(smooth(&[5, 9]), vec![5, 9], "不足 3 点原样");
        let pcm = [100i16, 0, 200, 0, 100];
        let got = smooth(&pcm);
        assert_eq!(got.len(), pcm.len(), "长度不变");
        assert_eq!(got[0], 100, "首点原值");
        assert_eq!(got[4], 100, "尾点原值");
        // windows(3) 逐点 (a+2b+c)>>2：w=[100,0,200]→75；w=[0,200,0]→(0+400+0)>>2=100；w=[200,0,100]→75
        assert_eq!(&got[1..4], &[75, 100, 75]);
    }

    #[test]
    fn level_maps_silence_to_zero_and_full_scale_to_one() {
        assert_eq!(level(&[]), 0.0);
        assert_eq!(level(&[0, 0, 0, 0]), 0.0);
        let full = [-32768i16, 32767, -32768, 32767];
        assert!((level(&full) - 1.0).abs() < 0.01, "{}", level(&full));
        let half = [-16384i16, 16383, -16384, 16383];
        let l = level(&half);
        assert!(l > 0.5 && l < 1.0, "{l}");
    }

    #[test]
    fn resample_changes_length_and_passes_identity_through() {
        let pcm = vec![100i16; 80];
        assert_eq!(resample(&pcm, 16_000, 16_000), pcm, "同率原样");
        let up = resample(&pcm, 8_000, 16_000);
        assert_eq!(up.len(), 160, "8k→16k 翻倍");
        let down = resample(&pcm, 16_000, 8_000);
        assert_eq!(down.len(), 40, "16k→8k 减半");
        assert!(resample(&[], 8_000, 16_000).is_empty());
    }
}
