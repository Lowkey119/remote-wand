import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Status = {
  state: "scanning" | "connected" | "blocked";
  profile: string | null;
  display: string | null;
  mode: string;
  detail: string | null;
};

type KeyEdge = {
  edge: "press" | "release";
  usage: string;
  button: string | null;
  profile: string;
  at: number;
};

type Perm = { id: string; label: string; granted: boolean; impact: string };
type MappingFile = { raw: string; path: string; exists: boolean };
type FrontTable = { front: string | null; bundle: string | null; table: string };

const STATUS_TEXT: Record<Status["state"], string> = {
  scanning: "正在查找遥控器",
  connected: "已接管",
  blocked: "设备打不开",
};

const MAX_KEYS = 60;

export default function App() {
  const [status, setStatus] = useState<Status | null>(null);
  const [perms, setPerms] = useState<Perm[]>([]);
  const [keys, setKeys] = useState<KeyEdge[]>([]);
  const [mapping, setMapping] = useState<MappingFile | null>(null);
  const [front, setFront] = useState<FrontTable | null>(null);
  const [draft, setDraft] = useState("");
  const [notice, setNotice] = useState<{ kind: "ok" | "bad"; text: string } | null>(null);
  const [saving, setSaving] = useState(false);
  // 正在编辑哪张表：null = 默认表，否则是那张前台专属表的 bundle id
  const [table, setTable] = useState<string | null>(null);

  const loadTable = useCallback((bundle: string | null) => {
    invoke<MappingFile>("remote_mapping", { bundle })
      .then((m) => {
        setMapping(m);
        setDraft(m.raw);
        setNotice(null);
      })
      .catch((e) => setNotice({ kind: "bad", text: `读取映射表失败：${e}` }));
  }, []);

  useEffect(() => {
    invoke<Status>("remote_status").then(setStatus).catch((e) => setNotice({ kind: "bad", text: `读取状态失败：${e}` }));
    invoke<Perm[]>("remote_perms").then(setPerms).catch(() => setPerms([]));
    loadTable(null);
    invoke<FrontTable>("remote_front").then(setFront).catch(() => {});
  }, [loadTable]);

  useEffect(() => {
    const stop = [
      listen<Status>("remote://status", (e) => setStatus(e.payload)),
      listen<KeyEdge>("remote://key", (e) =>
        setKeys((prev) => [e.payload, ...prev].slice(0, MAX_KEYS)),
      ),
      listen<FrontTable>("remote://front", (e) => setFront(e.payload)),
    ];
    return () => {
      stop.forEach((p) => void p.then((f) => f()));
    };
  }, []);

  const reloadPerms = useCallback(() => {
    invoke<Perm[]>("remote_perms").then(setPerms).catch(() => setPerms([]));
  }, []);

  const saveMapping = useCallback(async () => {
    try {
      JSON.parse(draft);
    } catch (e) {
      setNotice({ kind: "bad", text: `JSON 语法不对：${e}` });
      return;
    }
    setSaving(true);
    try {
      const n = await invoke<number>("remote_mapping_save", { raw: draft, bundle: table });
      setNotice({ kind: "ok", text: `已保存并生效，共 ${n} 个键` });
      // 生效表可能因为这次落盘换了，重新读一次（换表事件只在真的变了才推）
      invoke<FrontTable>("remote_front").then(setFront).catch(() => {});
    } catch (e) {
      setNotice({ kind: "bad", text: `保存失败：${e}` });
    } finally {
      setSaving(false);
    }
  }, [draft, table]);

  const dirty = mapping !== null && draft !== mapping.raw;
  // 正在编辑的专属表以 `table` 为准：前台一换就跟着改标签的话，编辑器里那张表就没名字了
  const appBundle = table ?? front?.bundle ?? null;
  const appLabel = table && table !== front?.bundle ? table : (front?.front ?? front?.bundle ?? "");

  const switchTable = useCallback(
    (bundle: string | null) => {
      if (bundle === table) return;
      // 切表会重读文件，未保存的改动就这么没了——拦住，让用户自己先落盘
      if (dirty) {
        setNotice({ kind: "bad", text: "当前这张表有未保存的改动，先保存或重新读取再切表" });
        return;
      }
      setTable(bundle);
      loadTable(bundle);
    },
    [table, dirty, loadTable],
  );

  return (
    <div className="min-h-full">
      <header className="sticky top-0 z-10 border-b border-line bg-canvas/95 backdrop-blur">
        <div className="mx-auto flex max-w-[1080px] items-center justify-between gap-6 px-6 py-3">
          <h1 className="text-[15px] font-semibold tracking-tight">remote-wand</h1>
          <DeviceStatus status={status} />
        </div>
      </header>

      <main className="mx-auto grid max-w-[1080px] grid-cols-1 gap-x-10 px-6 pb-16 lg:grid-cols-[minmax(0,1fr)_300px]">
        <div className="min-w-0">
          <Section
            title="实时按键"
            action={
              keys.length > 0 && (
                <Button onClick={() => setKeys([])}>清空</Button>
              )
            }
          >
            <KeyLog keys={keys} />
          </Section>

          <Section
            title="映射表"
            action={
              <div className="flex items-center gap-2">
                {dirty && <span className="text-[12px] text-warn">未保存</span>}
                <Button onClick={() => loadTable(table)}>重新读取</Button>
                <Button primary disabled={saving || !dirty} onClick={saveMapping}>
                  {saving ? "保存中" : "保存"}
                </Button>
              </div>
            }
          >
            <div className="mb-2 space-y-1 text-[12px] text-muted">
              <p>
                每个键三个槽：<Chip>click</Chip>
                <Sep />
                <Chip>double</Chip>
                <Sep />
                <Chip>long</Chip>
              </p>
              <p>
                动作类型：<Chip>shortcut</Chip>
                <Sep />
                <Chip>text</Chip>
                <Sep />
                <Chip>openApp</Chip>
                <Sep />
                <Chip>runCommand</Chip>
                <Sep />
                <Chip>focusInput</Chip>
                <Sep />
                <Chip>herdr</Chip>
                <Sep />
                <Chip>t3</Chip>
                <Sep />
                <Chip>orca</Chip>
                <Sep />
                <Chip>pointerMode</Chip>
              </p>
              <p>
                按应用换表：<Chip>tables/&lt;bundle-id&gt;.json</Chip>
                <Sep />
                按键覆盖默认表
              </p>
            </div>
            {appBundle && (
              <div className="mb-2 flex flex-wrap items-center gap-1" role="group" aria-label="编辑哪张映射表">
                <Seg active={table === null} onClick={() => switchTable(null)}>
                  默认表
                </Seg>
                <Seg active={table === appBundle} onClick={() => switchTable(appBundle)}>
                  {appLabel} 专属表
                </Seg>
              </div>
            )}
            <textarea
              aria-label="映射表 JSON"
              spellCheck={false}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              className="mono w-full resize-y rounded-[6px] border border-line bg-surface px-3 py-2 text-ink leading-relaxed focus:border-accent"
              style={{ minHeight: 240, tabSize: 2 }}
            />
            {mapping && (
              <p className="mt-2 truncate text-[12px] text-faint" title={mapping.path}>
                {mapping.exists ? "已存在" : "尚未创建"} · {mapping.path}
              </p>
            )}
            {front && (
              <p className="mt-1 truncate text-[12px] text-faint" title={front.table}>
                生效中 · 前台 {front.front ?? "读不到"} ·{" "}
                {front.table.split("/").pop()}
              </p>
            )}
          </Section>
        </div>

        <aside className="min-w-0">
          <Section title="授权" action={<Button onClick={reloadPerms}>重新检测</Button>}>
            <ul className="space-y-3">
              {perms.map((p) => (
                <li key={p.id}>
                  <div className="flex items-center justify-between gap-3">
                    <span className="font-medium">{p.label}</span>
                    {p.granted ? (
                      <span className="text-[12px] text-ok">已授予</span>
                    ) : (
                      <button
                        className="rounded-[6px] border border-line px-2 py-0.5 text-[12px] text-ink hover:bg-raised"
                        onClick={() => void invoke("remote_perm_open", { id: p.id }).catch(() => {})}
                      >
                        打开设置
                      </button>
                    )}
                  </div>
                  {!p.granted && <p className="mt-1 text-[12px] text-muted">{p.impact}</p>}
                </li>
              ))}
              {perms.length === 0 && <li className="text-[12px] text-muted">读不到授权状态。</li>}
            </ul>
          </Section>

          <Section title="设备">
            <dl className="space-y-2 text-[12px]">
              <Row k="型号" v={status?.display ?? "—"} />
              <Row k="档案" v={status?.profile ?? "—"} />
              <Row k="占用方式" v={status?.mode === "shared" ? "共享（系统照常收事件）" : "未打开"} />
            </dl>
            {status?.detail && (
              <p className="mt-3 rounded-[6px] bg-surface px-3 py-2 text-[12px] text-muted">
                {status.detail}
              </p>
            )}
          </Section>
        </aside>
      </main>

      {notice && (
        <div
          role="status"
          aria-live="polite"
          className={`fixed bottom-4 left-1/2 -translate-x-1/2 rounded-[6px] border px-4 py-2 text-[12px] shadow-sm ${
            notice.kind === "ok" ? "border-ok/40 bg-surface text-ok" : "border-bad/40 bg-surface text-bad"
          }`}
        >
          {notice.text}
        </div>
      )}
    </div>
  );
}

function DeviceStatus({ status }: { status: Status | null }) {
  const state = status?.state ?? "scanning";
  const tone = state === "connected" ? "text-ok" : state === "blocked" ? "text-bad" : "text-muted";
  const dot = state === "connected" ? "bg-ok" : state === "blocked" ? "bg-bad" : "bg-faint";
  return (
    <div aria-live="polite" className="flex min-w-0 items-center gap-2 text-[12px]">
      <span className={`h-2 w-2 shrink-0 rounded-full ${dot}`} />
      <span className={`shrink-0 font-medium ${tone}`}>{STATUS_TEXT[state]}</span>
      {status?.display && <span className="truncate text-muted">{status.display}</span>}
    </div>
  );
}

function KeyLog({ keys }: { keys: KeyEdge[] }) {
  if (keys.length === 0) {
    return (
      <p className="text-[12px] text-muted">
        还没收到按键。按一下遥控器，按键会立刻出现在这里。
      </p>
    );
  }
  return (
    <ul className="tnum max-h-64 divide-y divide-line overflow-y-auto rounded-[6px] border border-line">
      {keys.map((k, i) => (
        <li key={`${k.at}-${i}`} className="flex items-baseline gap-3 px-3 py-1.5 text-[12px]">
          <span className="text-faint">{new Date(k.at).toLocaleTimeString("zh-CN", { hour12: false })}</span>
          <span className="w-14 shrink-0 font-medium">{k.button ?? "未知键"}</span>
          <span className={k.edge === "press" ? "text-ok" : "text-faint"}>
            {k.edge === "press" ? "按下" : "释放"}
          </span>
          <span className="mono ml-auto text-faint">{k.usage}</span>
        </li>
      ))}
    </ul>
  );
}

function Section({
  title,
  action,
  children,
}: {
  title: string;
  action?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section className="border-t border-line py-5">
      <div className="mb-3 flex items-center justify-between gap-4">
        <h2 className="text-[13px] font-semibold">{title}</h2>
        {action}
      </div>
      {children}
    </section>
  );
}

function Seg({
  children,
  active,
  onClick,
}: {
  children: React.ReactNode;
  active: boolean;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      aria-pressed={active}
      className={`rounded-[6px] border px-2 py-0.5 text-[12px] transition-colors ${
        active
          ? "border-transparent bg-ink text-canvas"
          : "border-line bg-canvas text-muted hover:bg-raised"
      }`}
    >
      {children}
    </button>
  );
}

function Chip({ children }: { children: React.ReactNode }) {
  return (
    <code className="mono rounded-[4px] bg-surface px-1 py-0.5 text-ink">{children}</code>
  );
}

function Sep() {
  return <span className="px-1 text-faint">/</span>;
}

function Row({ k, v }: { k: string; v: string }) {
  return (
    <div className="flex items-baseline justify-between gap-3">
      <dt className="text-faint">{k}</dt>
      <dd className="truncate text-right">{v}</dd>
    </div>
  );
}

function Button({
  children,
  onClick,
  primary,
  disabled,
}: {
  children: React.ReactNode;
  onClick: () => void;
  primary?: boolean;
  disabled?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      disabled={disabled}
      className={`rounded-[6px] border px-3 py-1 text-[12px] transition-colors disabled:cursor-not-allowed ${
        primary
          ? "border-transparent bg-ink text-canvas hover:opacity-90 disabled:border-line disabled:bg-canvas disabled:text-faint"
          : "border-line bg-canvas text-ink hover:bg-raised disabled:text-faint"
      }`}
    >
      {children}
    </button>
  );
}
