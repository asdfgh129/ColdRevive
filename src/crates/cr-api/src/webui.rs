//! 内嵌 Web UI（FR-19 / W6.1 / W6.4；DOC-35 决定 2 选 B 后的唯一界面形态）。
//!
//! HTML/CSS/JS 全部在编译期嵌进二进制，运行时不写盘、不访问 CDN。
//! 默认关闭（`api.web_ui=false`）；开启时只占 `GET /` 与 `GET /ui/*`，不遮蔽任何既有端点。
//!
//! **不轮询**（ADR-008）：节点计数走 `/ws` 每秒推送；各页数据只在「首次进入」
//! 「用户点刷新」「用户提交操作」「WS 推送且任务数变化」时拉取。断线时界面如实
//! 变成「未连接」，而不是继续显示上一次的陈旧数字。
//!
//! 本界面按 eMule 的使用习惯分为：搜索 / 传输 / 共享文件 / KAD / 服务器 /
//! 连接 / 目录 / 限速。明确不做消息与 IRC。所有数据都来自真实接口；尚未接线的
//! 能力在页面上写明缺口编号，不用占位数字假装已实现。

/// 首页 HTML。外链只允许同源的 `/ui/*` 静态资产。
pub const INDEX_HTML: &str = r#"<!doctype html>
<html lang="zh">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>ColdRevive console</title>
<link rel="stylesheet" href="/ui/style.css">
</head>
<body>
<header>
  <div class="brand"><h1>ColdRevive</h1><span class="sub">eD2k / BT 控制台</span></div>
  <span id="conn" class="conn off" title="与守护进程的实时连接">未连接</span>
  <label class="secret">rpc-secret <input id="token" type="password" placeholder="如已启用" size="14" autocomplete="off"></label>
</header>

<nav id="nav" aria-label="页面导航">
  <button type="button" data-page="search" class="active">搜索</button>
  <button type="button" data-page="transfers">传输</button>
  <button type="button" data-page="shared">共享文件</button>
  <button type="button" data-page="kad">KAD</button>
  <button type="button" data-page="servers">服务器</button>
  <button type="button" data-page="connection">连接 / 端口</button>
  <button type="button" data-page="dirs">目录</button>
  <button type="button" data-page="limits">限速 / 设置</button>
</nav>

<div id="statusbar"><span id="node" class="hint">等待推送…</span></div>

<main>
<section data-view="search">
  <h2>搜索 <button type="button" data-reload>刷新</button></h2>
  <form id="server-search-form" class="bar-form">
    <input id="search-host" placeholder="server IP:端口，如 127.0.0.1:4232" size="30" autocomplete="off">
    <input id="search-term" placeholder="关键词" size="20" autocomplete="off">
    <input id="search-port" type="number" value="4662" title="本机回连 TCP 端口" size="8">
    <input id="search-timeout" type="number" value="12000" title="超时毫秒，上限 30000" size="9">
    <label class="check"><input id="search-public" type="checkbox"> 允许连接公网服务器</label>
    <button type="submit">搜索服务器</button>
  </form>
  <p class="hint">按 eMule 0.60d 的 0x01/0x40/0x16/0x33 发真实查询；返回的是服务器声称的候选源，未验证可达，不判 pass。</p>
  <div id="search-results" class="table-wrap"><span class="hint">尚未搜索</span></div>

  <h3>本地索引</h3>
  <form id="local-search-form" class="bar-form">
    <input id="local-term" placeholder="文件名 / 关键词 / eD2k hash" size="40" autocomplete="off">
    <button type="submit">在本地索引中查找</button>
  </form>
  <div id="local-results"><span class="hint">尚未搜索</span></div>
</section>

<section data-view="transfers" hidden>
  <h2>传输 <button type="button" data-reload>刷新</button></h2>
  <div id="global" class="cards"></div>
  <form id="add-task-form" class="bar-form">
    <input id="task-uri" placeholder="magnet: / http(s)://…/*.torrent / ed2k://…" size="52" autocomplete="off">
    <button type="submit">添加任务</button>
  </form>
  <h3>BT 任务</h3><div id="bt-tasks"><span class="hint">尚未加载</span></div>
  <h3>eD2k 任务</h3><div id="ed2k-tasks"><span class="hint">尚未加载</span></div>
</section>

<section data-view="shared" hidden>
  <h2>共享文件 <button type="button" data-reload>刷新</button></h2>
  <form id="index-form" class="bar-form">
    <input id="share-path" placeholder="要加入本地索引的文件或目录绝对路径" size="52" autocomplete="off">
    <button type="submit">加入索引</button>
  </form>
  <p class="hint">这里显示本地索引与已登记的 eD2k 供片任务；不等于 eMule 的共享浏览。后台扫描、hash 库持久化与 OP_OFFERFILES 主动发布仍未接 daemon（缺口 P0-06）。</p>
  <div id="shared-summary" class="cards"></div>
  <div id="shared-entries"><span class="hint">尚未加载</span></div>
  <h3>已登记的 eD2k 供片任务</h3><div id="shared-ed2k-tasks"></div>
</section>

<section data-view="kad" hidden>
  <h2>KAD <button type="button" data-reload>刷新</button></h2>
  <div id="kad-summary" class="cards"></div>
  <div id="kad-detail"><span class="hint">尚未加载</span></div>
  <p class="hint">本地 KAD 记账与 Mainline DHT 是两条独立轨道；ACK 只代表本机收到应答，不表示公网可检索。源码 pin 模块与真机闭环状态见缺口清单 P0-02 / P1-05。</p>
</section>

<section data-view="servers" hidden>
  <h2>服务器 <button type="button" data-reload>刷新</button></h2>
  <form id="servers-form" class="bar-form">
    <input id="server-met-path" placeholder="server.met 路径（留空用 workdir/server.met）" size="54" autocomplete="off">
    <button type="submit">读取 server.met</button>
  </form>
  <p class="hint">只解析本地 server.met 文件；不维护连接列表、不判定可达。可用条目的地址直接填入搜索页。</p>
  <div id="server-list"><span class="hint">尚未加载</span></div>
</section>

<section data-view="connection" hidden>
  <h2>连接 / 端口 <button type="button" data-reload>刷新</button></h2>
  <div id="connection-view" class="cards"><span class="hint">尚未加载</span></div>
  <details>
    <summary>完整有效配置（不含任何凭据值）</summary>
    <pre id="config-json">尚未加载</pre>
  </details>
  <p class="hint">端口来自启动配置，不是可达证明。最近登录观测只在做过一次真实 server 搜索后出现。</p>
</section>

<section data-view="dirs" hidden>
  <h2>目录 <button type="button" data-reload>刷新</button></h2>
  <div id="dirs-view"><span class="hint">尚未加载</span></div>
  <p class="hint">路径存在不代表已发布。后台目录扫描与 hash 库持久化仍未接 daemon（缺口 P0-06）。</p>
</section>

<section data-view="limits" hidden>
  <h2>限速 / 设置 <button type="button" data-reload>刷新</button></h2>
  <div id="limits-view" class="cards"><span class="hint">尚未加载</span></div>
  <h3>运行时开关</h3>
  <div class="acts">
    <button type="button" data-gate="status">查询 DHT 公共宣告闸门</button>
    <button type="button" data-gate="off">关闭公共宣告</button>
    <button type="button" data-gate="on">恢复公共宣告</button>
  </div>
  <div id="gate-result" class="hint">未查询</div>
  <pre id="gate-json"></pre>
  <p class="hint">除 DHT 公共宣告闸门可在运行时开关外，其余设置来自启动配置，需改文件并重启。阈值只用于拒绝新的唤醒，不承诺速率硬上限；eMule token/credit 限速仍未接入（缺口 P2-02）。</p>
</section>
</main>

<details><summary>最近一次操作结果</summary><pre id="op-json">尚未操作</pre></details>
<div id="err" role="status"></div>
<script src="/ui/app.js"></script>
</body>
</html>
"#;

pub const STYLE_CSS: &str = r#":root{color-scheme:dark}
*{box-sizing:border-box}
body{font:14px/1.55 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;background:#111;color:#ddd;margin:0 auto;padding:1rem 1.4rem 3rem;max-width:1280px}
header{display:flex;align-items:center;gap:1rem;flex-wrap:wrap}
.brand{display:flex;align-items:baseline;gap:.6rem}h1{font-size:1.35rem;margin:0}.sub{color:#888;font-size:.8rem}
.secret{font-size:.8rem;color:#888;display:flex;align-items:center;gap:.3rem}
.conn{font-size:.8rem;padding:.1rem .5rem;border-radius:999px;border:1px solid #444}
.conn.on{color:#7f7;border-color:#2a5}.conn.off{color:#f77;border-color:#633}
nav{display:flex;gap:.3rem;flex-wrap:wrap;margin:1rem 0 .8rem;border-bottom:1px solid #333;padding-bottom:.5rem}
nav button{background:transparent;border-color:transparent;color:#9ab;padding:.35rem .7rem}
nav button.active{background:#26333b;border-color:#3a6;color:#cff}
#statusbar{min-height:1.6rem}
h2{font-size:1.05rem;margin:1.2rem 0 .6rem;color:#7bd;display:flex;align-items:center;gap:.6rem}
h3{font-size:.92rem;margin:1.1rem 0 .4rem;color:#9ab}
section{margin-top:.5rem}.hint{color:#888;font-size:.85rem}
input,button{font:inherit;background:#1b1b1b;color:#ddd;border:1px solid #555;padding:.32rem .55rem;border-radius:4px}
button{cursor:pointer;background:#26333b}button:hover{background:#30434e}
button.ghost{background:transparent;font-size:.85rem}
label.check{display:inline-flex;align-items:center;gap:.25rem;color:#9ab;font-size:.85rem}
.bar-form{display:flex;gap:.4rem;flex-wrap:wrap;align-items:center;margin-bottom:.6rem}
.cards{display:flex;gap:.6rem;flex-wrap:wrap;margin:.5rem 0}
.card{background:#181818;border:1px solid #333;border-radius:6px;padding:.45rem .75rem;min-width:7rem}
.card .k{color:#888;font-size:.75rem}.card .v{font-size:1.05rem;word-break:break-all}
.table-wrap{overflow-x:auto}
table{border-collapse:collapse;width:100%;font-size:.82rem;margin:.4rem 0 1rem}
th,td{border:1px solid #333;padding:.35rem .45rem;text-align:left;vertical-align:top}
th{background:#1a2227;color:#9ab;white-space:nowrap}
td.num,th.num{text-align:right}.ellip{max-width:420px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.task{border:1px solid #333;border-radius:6px;padding:.55rem .7rem;margin-bottom:.45rem;background:#161616}
.task .row{display:flex;justify-content:space-between;gap:.6rem;flex-wrap:wrap}
.task .gid{color:#7bd}.task .st{color:#fd8}.task .name{word-break:break-all}
.bar{height:6px;background:#2a2a2a;border-radius:3px;margin:.45rem 0;overflow:hidden}
.bar>i{display:block;height:100%;background:#3a8;transition:width .3s}
.acts{display:flex;gap:.3rem;flex-wrap:wrap;margin-top:.4rem}.acts button{font-size:.8rem;padding:.15rem .5rem}
pre{background:#0c0c0c;border:1px solid #333;border-radius:6px;padding:.6rem;overflow:auto;max-height:26rem;white-space:pre-wrap;word-break:break-all}
details{margin-top:.8rem}summary{cursor:pointer;color:#9ab}
.ok{color:#7f7}.bad{color:#f77}.warn{color:#fd8}
#err{color:#f77;min-height:1.3rem;margin-top:1rem;white-space:pre-wrap}
"#;

pub const APP_JS: &str = r#""use strict";
const q = id => document.getElementById(id);
const esc = v => String(v === null || v === undefined ? '' : v)
  .replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const fmtBytes = n => {
  n = Number(n) || 0;
  const u = ['B','KiB','MiB','GiB','TiB']; let i = 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return (i ? n.toFixed(1) : n) + ' ' + u[i];
};
const setErr = m => { q('err').textContent = m || ''; };
const dash = v => (v === null || v === undefined || v === '') ? '—' : String(v);
const num = v => (v === null || v === undefined || v === '') ? '—' : Number(v).toLocaleString();

function token() {
  const t = q('token').value.trim();
  return t ? 'token:' + t : null;
}
// 只存在本标签页，不落 localStorage，避免共享机器上留痕。
try { q('token').value = sessionStorage.getItem('cr-token') || ''; } catch (e) {}
q('token').addEventListener('change', () => {
  try { sessionStorage.setItem('cr-token', q('token').value.trim()); } catch (e) {}
});

async function rpc(method, params) {
  const body = {jsonrpc:'2.0', id:Date.now(), method, params};
  const r = await fetch('/jsonrpc', {method:'POST', headers:{'content-type':'application/json'}, body:JSON.stringify(body)});
  if (!r.ok) throw new Error('HTTP ' + r.status);
  const j = await r.json();
  if (j.error) throw new Error(j.error.message || ('rpc ' + j.error.code));
  return j.result;
}
const withToken = args => { const t = token(); return t ? [t].concat(args) : args; };
const ui = (method, args) => rpc('coldrevive.' + method, withToken(args || []));
const act = (name, args) => rpc('coldrevive.uiAction', withToken([name, args || []]));

function cards(id, rows) {
  q(id).innerHTML = rows.map(([k, v]) =>
    '<div class="card"><div class="k">' + esc(k) + '</div><div class="v">' + esc(dash(v)) + '</div></div>').join('');
}
function table(id, cols, rows, empty) {
  if (!rows.length) { q(id).innerHTML = '<span class="hint">' + esc(empty || '暂无数据') + '</span>'; return; }
  const head = cols.map(c => '<th' + (c.num ? ' class="num"' : '') + '>' + esc(c.k) + '</th>').join('');
  const body = rows.map(r => '<tr>' + cols.map(c =>
    '<td' + (c.num ? ' class="num"' : '') + (c.ellip ? ' class="ellip" title="' + esc(r[c.k]) + '"' : '') + '>' +
    (c.html ? c.html(r) : esc(dash(r[c.k]))) + '</td>').join('') + '</tr>').join('');
  q(id).innerHTML = '<div class="table-wrap"><table><thead><tr>' + head + '</tr></thead><tbody>' + body + '</tbody></table></div>';
}

// ---- 实时连接：/ws 每秒推一帧；断线如实显示并退避重连。 ----
let ws = null, lastSeedTasks = null, retry = 0;
function setConn(on, label) {
  const el = q('conn');
  el.className = 'conn ' + (on ? 'on' : 'off');
  el.textContent = label;
}
function connect() {
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
  setConn(false, retry ? '重连中…' : '连接中…');
  ws = new WebSocket(proto + '//' + location.host + '/ws');
  ws.onopen = () => { retry = 0; setConn(true, '已连接'); setErr(''); loadPage(current); };
  ws.onmessage = ev => {
    let s; try { s = JSON.parse(ev.data); } catch (e) { return; }
    q('node').textContent = '节点 ' + dash(s.node) + ' · 活跃种子 ' + dash(s.seed_tasks) +
      ' · 累计上传 ' + fmtBytes(s.served_bytes) + ' · ' + new Date(s.ts_ms || Date.now()).toLocaleTimeString();
    if (lastSeedTasks !== null && s.seed_tasks !== lastSeedTasks && current === 'transfers') loadPage('transfers');
    lastSeedTasks = s.seed_tasks;
  };
  ws.onclose = () => {
    setConn(false, '已断开');
    setErr('与守护进程的连接已断开（守护进程可能已停止）。重试中…');
    retry = Math.min(retry + 1, 6);
    setTimeout(connect, Math.min(1000 * retry, 8000));
  };
  ws.onerror = () => { try { ws.close(); } catch (e) {} };
}

// ---- 各页加载器：全部读真实接口，失败显式报错。 ----
async function loadSearch() {
  await loadServers();
}
async function loadTransfers() {
  const stat = await rpc('aria2.getGlobalStat', withToken([[]]));
  cards('global', [
    ['下载速度', fmtBytes(stat.downloadSpeed) + '/s'], ['上传速度', fmtBytes(stat.uploadSpeed) + '/s'],
    ['活跃', stat.numActive], ['等待', stat.numWaiting], ['已停止', stat.numStopped],
  ]);
  const lists = await Promise.all([
    rpc('aria2.tellActive', withToken([[]])),
    rpc('aria2.tellWaiting', withToken([[]])),
    rpc('aria2.tellStopped', withToken([[]])),
  ]);
  const all = [].concat(lists[0] || [], lists[1] || [], lists[2] || []);
  table('bt-tasks',
    [{k:'name',ellip:true},{k:'status'},{k:'gid'},{k:'progress',num:true,html:r => {
       const done = Number(r.completedLength || 0), total = Number(r.totalLength || 0);
       return (total ? (done * 100 / total).toFixed(1) : '0.0') + '%';
     }},{k:'speed',num:true,html:r => fmtBytes(r.downloadSpeed) + '/s'},
     {k:'操作',html:r => r.status === 'active'
       ? '<button data-act="pause" data-gid="' + esc(r.gid) + '">暂停</button>'
       : '<button data-act="resume" data-gid="' + esc(r.gid) + '">继续</button>'}],
    all.map(t => ({name:t.name || t.uri, status:t.status, gid:t.gid,
      completedLength:t.completedLength, totalLength:t.totalLength, downloadSpeed:t.downloadSpeed})),
    '暂无 BT 任务');
  const ed2k = await ui('ed2kStatus', [[]]);
  const tasks = ed2k.tasks || [];
  table('ed2k-tasks', [{k:'gid'},{k:'status'},{k:'name',ellip:true},{k:'note',ellip:true}], tasks, '暂无 eD2k 任务');
}
async function loadShared() {
  const d = await ui('uiShared');
  cards('shared-summary', [
    ['索引条目', d.entry_count], ['已发布 KAD', d.kad_published_count],
    ['索引状态', d.index_open_status],
  ]);
  table('shared-entries',
    [{k:'name',ellip:true},{k:'size',num:true,html:r => fmtBytes(r.size)},
     {k:'ed2k_hash',ellip:true},{k:'state'},
     {k:'kad_published',html:r => r.kad_published ? '<span class="ok">是</span>' : '否'},
     {k:'操作',html:r => '<button data-share="publish" data-path="' + esc(r.path) + '">发布 key</button>' +
       '<button data-share="serve" data-path="' + esc(r.path) + '">供片</button>' +
       '<button data-share="links" data-hash="' + esc(r.file_hash) + '">ed2k 链接</button>'}],
    d.entries || [], '索引为空');
  const et = d.ed2k_tasks && d.ed2k_tasks.tasks ? d.ed2k_tasks.tasks : [];
  table('shared-ed2k-tasks', [{k:'gid'},{k:'status'},{k:'name',ellip:true}], et, '暂无供片任务');
}
async function loadKad() {
  const d = await ui('uiKad');
  const h = d.health || {}, kad = d.keys && d.keys.kad ? d.keys.kad : {}, dh = d.dht || {};
  cards('kad-summary', [
    ['已发布条目', h.published_entries], ['关键词数', h.keywords_total],
    ['待刷新', h.due], ['已过期', h.expired],
    ['DHT 启用', dh.enabled ? '是' : '否'], ['DHT 已验证', dh.verified],
  ]);
  q('kad-detail').innerHTML = '<h3>发布 key</h3><pre>' + esc(JSON.stringify(kad.published_keys || [], null, 2)) +
    '</pre><h3>KAD 健康</h3><pre>' + esc(JSON.stringify(h, null, 2)) +
    '</pre><h3>周期重发布</h3><pre>' + esc(JSON.stringify(d.republish, null, 2)) + '</pre>';
}
async function loadServers() {
  const path = q('server-met-path').value.trim();
  const d = await ui('uiServers', path ? [path] : []);
  table('server-list',
    [{k:'ip'},{k:'port',num:true},{k:'name',ellip:true},{k:'users',num:true},
     {k:'files',num:true},{k:'ping',num:true},
     {k:'操作',html:r => '<button data-use-server="' + esc(r.ip) + ':' + esc(r.port) + '">用于搜索</button>'}],
    d.entries || [], d.error || 'server.met 为空');
}
async function loadConnection() {
  const d = await ui('uiConnection');
  cards('connection-view', [
    ['绑定地址', d.bind], ['HTTP 端口', d.http_port],
    ['UDP 唤醒端口', d.wake_udp_port], ['BT 端口', d.bt_port],
    ['NAT 自动映射', d.nat && d.nat.auto_map ? '开' : '关'], ['打洞优先', d.nat && d.nat.punch_route ? '开' : '关'],
    ['最近登录 ID', d.last_login ? (d.last_login.client_id || '—') : '未搜索过'],
    ['最近登录 HighID', d.last_login ? dash(d.last_login.high_id) : '未搜索过'],
  ]);
  const cfg = await ui('uiConfig');
  q('config-json').textContent = JSON.stringify(cfg, null, 2);
}
async function loadDirs() {
  const d = await ui('uiDirs');
  table('dirs-view', [{k:'key'},{k:'path',ellip:true},
    {k:'exists',html:r => r.path.exists ? '<span class="ok">存在</span>' : '<span class="bad">缺失</span>'},
    {k:'kind',html:r => r.path.kind}], d.dirs || [], '无路径');
}
async function loadLimits() {
  const d = await ui('uiLimits');
  cards('limits-view', [
    ['上行比值', d.configured.background_upload_ratio],
    ['参考链路 B/s', num(d.configured.reference_link_bps)],
    ['上行上限 B/s', num(d.configured.max_upload_bytes_per_sec)],
    ['实测上行 B/s', num(d.observed.up_bps)], ['对端数', num(d.observed.peers)],
    ['RSS MiB', num(d.observed.rss_mb)],
  ]);
  const gate = await act('dht-gate', ['status']);
  if (!gate.error) q('gate-result').textContent = '公共宣告：' + (gate.enabled_by_config ? '配置开启' : '配置关闭') +
    '；运行时已关闭：' + (gate.killed ? '是' : '否');
}

const loaders = {
  search: loadSearch, transfers: loadTransfers, shared: loadShared, kad: loadKad,
  servers: loadServers, connection: loadConnection, dirs: loadDirs, limits: loadLimits,
};
let current = 'search';
async function loadPage(name) {
  current = name;
  try { await loaders[name](); setErr(''); }
  catch (e) { setErr('读取「' + name + '」失败：' + e.message +
    (token() ? '' : '（若已启用 rpc-secret，请在右上角填写）')); }
}

document.querySelectorAll('#nav button').forEach(b => b.addEventListener('click', () => {
  document.querySelectorAll('#nav button').forEach(x => x.classList.toggle('active', x === b));
  document.querySelectorAll('main section').forEach(s => { s.hidden = s.dataset.view !== b.dataset.page; });
  loadPage(b.dataset.page);
}));
document.querySelectorAll('[data-reload]').forEach(b => b.addEventListener('click', () => loadPage(current)));

q('server-search-form').addEventListener('submit', async e => {
  e.preventDefault();
  const host = q('search-host').value.trim(), term = q('search-term').value.trim();
  if (!host || !term) return;
  try {
    const d = await ui('uiServerSearch', [host, term,
      Number(q('search-port').value) || 4662,
      Number(q('search-timeout').value) || 12000,
      q('search-public').checked]);
    table('search-results',
      [{k:'name',ellip:true},{k:'size',num:true,html:r => fmtBytes(r.size)},
       {k:'sources',num:true},{k:'complete_sources',num:true},{k:'file_id',ellip:true},
       {k:'port',num:true},{k:'high_id_candidate',html:r => r.high_id_candidate ? 'HighID 候选' : 'LowID'}],
      d.files || [], d.error || '没有结果');
    setErr(d.error || '');
  } catch (err) { setErr('服务器搜索失败：' + err.message); }
});
q('local-search-form').addEventListener('submit', async e => {
  e.preventDefault();
  const term = q('local-term').value.trim();
  if (!term) return;
  try {
    const d = await ui('uiLocalSearch', [term]);
    table('local-results', [{k:'name',ellip:true},{k:'size',num:true,html:r => fmtBytes(r.size)},
      {k:'ed2k_hash',ellip:true},{k:'state'}], d.entries || [], '本地索引无匹配');
    setErr('');
  } catch (err) { setErr('本地搜索失败：' + err.message); }
});
q('add-task-form').addEventListener('submit', async e => {
  e.preventDefault();
  const uri = q('task-uri').value.trim();
  if (!uri) return;
  try {
    if (uri.startsWith('ed2k://')) {
      const r = await act('ed2k-link', [uri]);
      if (r.error) throw new Error(r.error);
    } else {
      await rpc('aria2.addUri', withToken([[uri]]));
    }
    q('task-uri').value = ''; setErr(''); await loadPage('transfers');
  } catch (err) { setErr('添加失败：' + err.message); }
});
q('index-form').addEventListener('submit', async e => {
  e.preventDefault();
  const path = q('share-path').value.trim();
  if (!path) return;
  try {
    const r = await act('index', [path]);
    if (r.error) throw new Error(r.error);
    q('share-path').value = ''; setErr(''); await loadPage('shared');
  } catch (err) { setErr('加入索引失败：' + err.message); }
});
q('servers-form').addEventListener('submit', async e => {
  e.preventDefault(); await loadPage('servers');
});
q('search-results').addEventListener('click', e => {
  const b = e.target.closest('[data-use-server]');
  if (!b) return;
  q('search-host').value = b.dataset.useServer;
  setErr('已填入搜索地址，请确认关键词和“允许公网”选项后提交。');
});
q('shared-entries').addEventListener('click', async e => {
  const b = e.target.closest('[data-share]');
  if (!b) return;
  const map = {publish:['publish',[b.dataset.path]], serve:['ed2k-serve',[b.dataset.path]],
    links:['ed2k-links',[b.dataset.hash]]};
  const [name, args] = map[b.dataset.share] || [];
  if (!name) return;
  try {
    const r = await act(name, args);
    if (r.error) throw new Error(r.error);
    q('op-json').textContent = JSON.stringify(r, null, 2);
    setErr(''); await loadPage('shared');
  } catch (err) { setErr('共享操作失败：' + err.message); }
});
document.querySelectorAll('[data-gate]').forEach(b => b.addEventListener('click', async () => {
  try {
    const r = await act('dht-gate', [b.dataset.gate]);
    if (r.error) throw new Error(r.error);
    q('gate-json').textContent = JSON.stringify(r, null, 2);
    q('gate-result').textContent = '已执行：' + b.dataset.gate;
    setErr(''); await loadPage('limits');
  } catch (err) { setErr('闸门操作失败：' + err.message); }
}));
q('bt-tasks').addEventListener('click', async e => {
  const b = e.target.closest('button[data-act]');
  if (!b) return;
  const methods = {pause:'aria2.pause', resume:'aria2.resume'};
  const method = methods[b.dataset.act];
  if (!method) return;
  try { await rpc(method, withToken([b.dataset.gid])); setErr(''); await loadPage('transfers'); }
  catch (err) { setErr('任务操作失败：' + err.message); }
});

connect();
loadPage(current);
"#;

pub const CONTENT_TYPE: &str = "text/html; charset=utf-8";
pub const CSS_CONTENT_TYPE: &str = "text/css; charset=utf-8";
pub const JS_CONTENT_TYPE: &str = "application/javascript; charset=utf-8";

/// 只有首页与同源静态资产交给 Web UI；任何已存在的端点都不被它遮蔽。
pub fn is_web_ui_path(path: &str, enabled: bool) -> bool {
    enabled && matches!(path, "/" | "/index.html")
}

/// 编译期嵌入的 `/ui/*` 资产。没有外部资源，也没有路径拼接，查表命中才返回。
pub fn asset(path: &str, enabled: bool) -> Option<(&'static str, &'static str)> {
    if !enabled { return None; }
    match path {
        "/ui/style.css" => Some((CSS_CONTENT_TYPE, STYLE_CSS)),
        "/ui/app.js" => Some((JS_CONTENT_TYPE, APP_JS)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_are_self_contained() {
        assert!(INDEX_HTML.starts_with("<!doctype html>"));
        assert!(INDEX_HTML.contains("/ui/app.js") && INDEX_HTML.contains("/ui/style.css"));
        for needle in ["http://", "https://", "<script src=\"http", "@import"] {
            assert!(!INDEX_HTML.contains(needle), "外部资源引用: {needle}");
        }
        for (name, body) in [("css", STYLE_CSS), ("js", APP_JS)] {
            assert!(!body.contains("http://") && !body.contains("https://"),
                    "{name} 引用了外部资源");
        }
        // 决定 2 选 B 之后界面会继续长，但必须仍然是「一个内嵌页面」，不能膨胀成
        // 需要构建步骤的 SPA。上限按可读性给，不按字节抠。
        assert!(INDEX_HTML.len() < 32768, "首页过大: {} B", INDEX_HTML.len());
        assert!(APP_JS.len() < 131072, "脚本过大: {} B", APP_JS.len());
    }

    #[test]
    fn ui_uses_push_not_polling() {
        // ADR-008：状态推送必须走 WebSocket，禁止定时轮询。
        assert!(APP_JS.contains("new WebSocket"), "界面必须建立 /ws 连接");
        assert!(APP_JS.contains("/ws"), "必须连到 /ws");
        assert!(!APP_JS.contains("setInterval"), "禁止定时轮询：改用 WS 推送驱动");
    }

    #[test]
    fn disconnects_are_reported_not_hidden() {
        // 断线时不能保留旧数字装作正常。
        assert!(APP_JS.contains("onclose"), "必须处理断线");
        assert!(APP_JS.contains("已断开"), "断线必须有可见文案");
        assert!(APP_JS.contains("setTimeout(connect"), "断线后要有退避重连");
    }

    #[test]
    fn ui_exposes_token_hint_and_task_actions() {
        assert!(APP_JS.contains("rpc-secret"), "必须提示 token 输入位置");
        for method in [
            "aria2.tellActive", "aria2.tellWaiting", "aria2.tellStopped",
            "aria2.addUri", "aria2.pause", "aria2.resume",
        ] {
            assert!(APP_JS.contains(method), "缺少任务操作 {method}");
        }
        assert!(APP_JS.contains("读取任务失败") || APP_JS.contains("读取「"), "读取失败必须可见");
        assert!(APP_JS.contains("添加失败"), "添加失败必须可见");
        assert!(APP_JS.contains("连接已断开"), "断线原因必须可见");
    }

    #[test]
    fn all_emule_style_pages_exist_and_no_chat() {
        for view in ["search", "transfers", "shared", "kad", "servers",
                     "connection", "dirs", "limits"] {
            assert!(INDEX_HTML.contains(&format!("data-view=\"{}\"", view)), "缺少页面 {view}");
            assert!(APP_JS.contains(&format!("{}: load", view)), "缺少加载器 {view}");
        }
        for forbidden in ["IRC", "聊天", "消息中心"] {
            assert!(!INDEX_HTML.contains(forbidden), "不应包含 {forbidden}");
            assert!(!APP_JS.contains(forbidden), "不应包含 {forbidden}");
        }
    }

    #[test]
    fn pages_read_real_endpoints_and_label_gaps() {
        for method in ["ui('uiConfig')", "ui('uiServers'", "ui('uiShared')", "ui('uiKad')",
                       "ui('uiDirs'", "ui('uiLimits')", "ui('uiConnection')",
                       "ui('uiServerSearch'", "ui('uiLocalSearch'", "ui('ed2kStatus'"] {
            assert!(APP_JS.contains(method), "未接真实接口: {method}");
        }
        // 尚未接线的能力必须写明缺口编号，不能用占位数字假装可用。
        for gap in ["P0-06", "P2-02"] {
            assert!(INDEX_HTML.contains(gap), "缺口 {gap} 未标注");
        }
        assert!(APP_JS.contains("evidence_valid_for_pass") == false);
    }

    #[test]
    fn web_ui_does_not_shadow_existing_endpoints() {
        for p in ["/health", "/api/v1/status", "/cli", "/inject", "/jsonrpc", "/announce",
                  "/scrape", "/torrent/abc", "/nat/advertise", "/nat/public",
                  "/openapi.json", "/ws", "/health?x=1"] {
            assert!(!is_web_ui_path(p, true), "Web UI 遮蔽了 {p}");
            assert!(asset(p, true).is_none(), "静态资产遮蔽了 {p}");
        }
        assert!(is_web_ui_path("/", true));
        assert!(is_web_ui_path("/index.html", true));
        assert!(!is_web_ui_path("/", false));
        assert!(asset("/ui/app.js", true).is_some());
        assert!(asset("/ui/style.css", true).is_some());
        assert!(asset("/ui/app.js", false).is_none());
    }
}
