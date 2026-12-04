// 实物图 + 热点层：遥控器用实拍照，热点按照片标定坐标定位；连线端点登记给 KeyMapPanel。
//
// 图取自 llm-switch 的 remote-hi.webp（同一块小米遥控器的实拍照，用户 2026-12-04 要求完整引用）。
// 下面是这张照片的标定数据，不是代码：换图必须重新量热点，否则圈会漂离键帽。
import { useCallback, useRef, useState } from "react";
import remoteImg from "./assets/remote-hi.webp";

/** 统一热点直径（占图宽 %）：键帽黑圆的均值，方向键位也用这一个尺寸。 */
const HOT_D = 26.89;
/** 热点圆心盒左上角（% 图坐标）；id 与 Rust 的 RemoteButton::id() 一致。 */
const HOTS: Record<string, { l: number; t: number }> = {
  power: { l: 12.92, t: 4.84 },
  mic: { l: 59.55, t: 4.84 },
  up: { l: 36.82, t: 16.68 },
  left: { l: 5.92, t: 28.13 },
  ok: { l: 36.51, t: 28.17 },
  right: { l: 66.73, t: 28.08 },
  down: { l: 36.72, t: 39.45 },
  back: { l: 16.79, t: 50.92 },
  volumeUp: { l: 56.06, t: 50.57 },
  home: { l: 16.79, t: 64.92 },
  volumeDown: { l: 56.0, t: 64.66 },
  menu: { l: 16.71, t: 78.89 },
  tv: { l: 55.78, t: 78.89 },
};

export function RemoteImage({
  keys,
  flash,
  onSelect,
  onHover,
  regHot,
  onMeasure,
}: {
  keys: { id: string; label: string }[];
  flash: Record<string, number>;
  onSelect: (id: string) => void;
  onHover: (id: string | null) => void;
  regHot: (id: string, el: HTMLButtonElement | null) => void;
  onMeasure: () => void;
}) {
  const [loaded, setLoaded] = useState(false);
  // 回调挂 ref：图只量一次，不让父层每次重渲染都重新触发 load 监听。
  const measureRef = useRef(onMeasure);
  measureRef.current = onMeasure;
  const imgRef = useCallback((el: HTMLImageElement | null) => {
    if (!el) return;
    const ready = () => {
      setLoaded(true);
      measureRef.current();
    };
    if (el.complete && el.naturalWidth) ready();
    else el.addEventListener("load", ready, { once: true });
  }, []);

  return (
    <div className="relative mx-auto w-[200px] shrink-0 select-none">
      <img ref={imgRef} src={remoteImg} alt="小米蓝牙遥控器实物图" className="block w-full rounded-[8px]" />
      {loaded && (
        <div className="absolute inset-0">
          {keys
            .filter((k) => HOTS[k.id])
            .map((k) => {
              const h = HOTS[k.id];
              const live = Date.now() - (flash[k.id] ?? 0) < 260;
              return (
                <button
                  key={k.id}
                  type="button"
                  ref={(el) => regHot(k.id, el)}
                  title={k.label}
                  aria-label={k.label}
                  onClick={() => onSelect(k.id)}
                  onMouseEnter={() => onHover(k.id)}
                  onMouseLeave={() => onHover(null)}
                  className={`absolute rounded-full border-2 transition-colors ${
                    live
                      ? "border-accent bg-accent/40 ring-4 ring-accent/30"
                      : "border-transparent hover:border-accent/60"
                  }`}
                  style={{ left: `${h.l}%`, top: `${h.t}%`, width: `${HOT_D}%`, aspectRatio: "1" }}
                />
              );
            })}
        </div>
      )}
    </div>
  );
}
