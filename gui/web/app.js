import { invoke } from './vendor/core.js';
import { listen } from './vendor/event.js';

// ---------------------------------------------------------------------------
// DOM 快捷方式
// ---------------------------------------------------------------------------
const $ = (id) => document.getElementById(id);
const el = {};
for (const id of [
  'versionChip', 'themeToggle', 'inspectBtn', 'pullBtn', 'cancelBtn',
  'image', 'platform', 'format', 'registry', 'mirrors', 'proxy', 'output',
  'jobs', 'retries', 'timeout', 'username', 'password', 'compress', 'cleanCache',
  'pickOutput', 'statusPill', 'stageText', 'totalPct', 'totalFill', 'speedText',
  'sizeText', 'layers', 'layersEmpty', 'layersCount', 'log', 'clearLog',
  'resultCard', 'resultPath', 'resultMeta', 'revealBtn', 'copyCmdBtn',
  'inspectModal', 'inspectBody', 'inspectClose', 'inspectApply', 'toast',
]) el[id] = $(id);

let state = {
  busy: false,
  inspectInfo: null,
  lastResult: null,
  layerBars: new Map(),
};

// ---------------------------------------------------------------------------
// 工具
// ---------------------------------------------------------------------------
function human(n) {
  if (n == null || isNaN(n)) return '—';
  const U = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  if (n < 1024) return `${n} B`;
  let v = n, i = 0;
  while (v >= 1024 && i + 1 < U.length) { v /= 1024; i++; }
  return `${v.toFixed(2)} ${U[i]}`;
}
function now() {
  const d = new Date();
  return `${String(d.getHours()).padStart(2,'0')}:${String(d.getMinutes()).padStart(2,'0')}:${String(d.getSeconds()).padStart(2,'0')}`;
}
function toast(msg, isErr = false) {
  el.toast.textContent = msg;
  el.toast.classList.toggle('error', isErr);
  el.toast.classList.add('show');
  clearTimeout(toast._t);
  toast._t = setTimeout(() => el.toast.classList.remove('show'), 2600);
}
function logLine(text, level = '') {
  const div = document.createElement('div');
  div.className = 'log-line' + (level ? ' ' + level : '');
  div.innerHTML = `<span class="ts">[${now()}]</span>${escapeHtml(text)}`;
  el.log.appendChild(div);
  el.log.scrollTop = el.log.scrollHeight;
  while (el.log.children.length > 200) el.log.removeChild(el.log.firstChild);
}
function escapeHtml(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
}
function setStatus(text, cls = '') {
  el.statusPill.textContent = text;
  el.statusPill.className = 'status-pill' + (cls ? ' ' + cls : '');
}
function splitList(s) {
  return s.split(/[,，]/).map(x => x.trim()).filter(Boolean);
}
function num(id) {
  const v = $(id).value.trim();
  return v === '' ? undefined : Number(v);
}

// ---------------------------------------------------------------------------
// 表单 -> 参数
// ---------------------------------------------------------------------------
function collectArgs() {
  return {
    image: el.image.value.trim(),
    registry: el.registry.value.trim() || null,
    platform: el.platform.value || null,
    output: el.output.value.trim() || null,
    format: el.format.value,
    mirrors: splitList(el.mirrors.value),
    proxy: el.proxy.value.trim() || null,
    username: el.username.value.trim() || null,
    password: el.password.value || null,
    jobs: num('jobs'),
    retries: num('retries'),
    timeout: num('timeout'),
    compress: el.compress.checked,
    cleanCache: el.cleanCache.checked,
  };
}

// ---------------------------------------------------------------------------
// 进度事件渲染
// ---------------------------------------------------------------------------
function resetProgress() {
  el.totalFill.style.width = '0%';
  el.totalPct.textContent = '0%';
  el.speedText.textContent = '—';
  el.sizeText.textContent = '0 B / 0 B';
  el.layers.innerHTML = '';
  el.layers.appendChild(el.layersEmpty);
  el.layersEmpty.style.display = 'flex';
  state.layerBars.clear();
  el.resultCard.classList.remove('show');
}

function ensureLayer(index, count) {
  let bar = state.layerBars.get(index);
  if (bar) return bar;
  el.layersEmpty.style.display = 'none';
  const item = document.createElement('div');
  item.className = 'layer-item';
  item.innerHTML = `
    <div class="layer-top">
      <span class="layer-name">层 <b>${index + 1}</b> / ${count || '?'}</span>
      <span class="layer-status">等待中</span>
    </div>
    <div class="layer-track"><div class="layer-fill"></div></div>`;
  el.layers.appendChild(item);
  bar = { item, fill: item.querySelector('.layer-fill'), status: item.querySelector('.layer-status') };
  state.layerBars.set(index, bar);
  return bar;
}

function handleEvent(ev) {
  const k = ev.kind;
  switch (k) {
    case 'banner':
      logLine(`镜像 ${ev.image} · 平台 ${ev.platform} · 格式 ${ev.format}`, 'info');
      el.stageText.textContent = `准备 ${ev.image}`;
      break;
    case 'stage':
      el.stageText.textContent = ev.text;
      logLine(ev.text);
      break;
    case 'panel': {
      const rows = (ev.rows || []).map(([k, v]) => `${k}: ${v}`).join('  |  ');
      logLine(`[${ev.title}] ${rows}`);
      break;
    }
    case 'total': {
      const pct = ev.total > 0 ? Math.min(100, (ev.done / ev.total) * 100) : 0;
      el.totalFill.style.width = pct.toFixed(1) + '%';
      el.totalPct.textContent = pct.toFixed(0) + '%';
      el.sizeText.textContent = `${human(ev.done)} / ${human(ev.total)}`;
      break;
    }
    case 'layer': {
      const bar = ensureLayer(ev.index, ev.count);
      const pct = ev.total > 0 ? Math.min(100, (ev.done / ev.total) * 100) : 0;
      bar.fill.style.width = pct.toFixed(1) + '%';
      const status = ev.status && ev.status.trim() ? ev.status.trim() : `${pct.toFixed(0)}% · ${human(ev.done)}`;
      bar.status.textContent = status;
      break;
    }
    case 'log':
      logLine(ev.text, ev.level === 'warn' ? 'warn' : ev.level === 'debug' ? '' : '');
      break;
    case 'summary':
      showResult(ev.rows, ev.hint);
      break;
    case 'error':
      logLine(ev.text, 'error');
      break;
    case 'finished':
      break;
  }
}

function showResult(rows, hint) {
  const get = (k) => (rows.find(r => r[0] === k) || [,'—'])[1];
  el.resultPath.textContent = get('产物');
  el.resultMeta.textContent = `大小 ${get('大小')}  ·  ${get('层数')} 层  ·  耗时 ${get('耗时')}`;
  el.resultCard.classList.add('show');
  state.lastResult = { output: get('产物'), hint };
}

// ---------------------------------------------------------------------------
// 交互
// ---------------------------------------------------------------------------
async function inspect() {
  const image = el.image.value.trim();
  if (!image) { toast('请先填写镜像引用', true); return; }
  el.inspectBtn.disabled = true;
  el.inspectBtn.textContent = '解析中…';
  try {
    const args = {
      image,
      registry: el.registry.value.trim() || null,
      platform: el.platform.value || null,
      proxy: el.proxy.value.trim() || null,
      mirrors: splitList(el.mirrors.value),
    };
    const info = await invoke('inspect_image', { args });
    state.inspectInfo = info;
    renderInspect(info);
    el.inspectModal.classList.add('show');
    logLine(`解析成功：${info.repoTag} · 来源 ${info.endpoint}`, 'info');
  } catch (e) {
    toast('解析失败：' + e, true);
    logLine('解析失败：' + e, 'error');
  } finally {
    el.inspectBtn.disabled = false;
    el.inspectBtn.textContent = '解析 ↗';
  }
}

function renderInspect(info) {
  const platforms = info.platforms || [];
  el.inspectBody.innerHTML = `
    <dl class="kv-grid">
      <dt>镜像</dt><dd>${escapeHtml(info.image)}</dd>
      <dt>仓库标签</dt><dd>${escapeHtml(info.repoTag)}</dd>
      <dt>来源</dt><dd>${escapeHtml(info.endpoint)} ${info.fromMirror ? '（镜像源）' : '（官方）'}</dd>
      <dt>当前平台</dt><dd>${escapeHtml(info.selectedPlatform)}</dd>
      <dt>Manifest</dt><dd>${escapeHtml(info.manifestDigest)}</dd>
    </dl>
    <div style="font-size:12px;color:var(--txt-dim);margin-bottom:10px">可选平台（点击选择）：</div>
    <div class="platform-list" id="platformList">
      ${platforms.map(p => `<span class="platform-chip ${p === info.selectedPlatform ? 'active' : ''}" data-p="${escapeHtml(p)}">${escapeHtml(p)}</span>`).join('') || '<span style="color:var(--txt-mute);font-size:12px">该镜像为单平台 manifest</span>'}
    </div>
    <div class="code-block">${escapeHtml((info.manifestJson || '').slice(0, 1200))}</div>`;
  el.inspectBody.querySelectorAll('.platform-chip').forEach(chip => {
    chip.addEventListener('click', () => {
      el.inspectBody.querySelectorAll('.platform-chip').forEach(c => c.classList.remove('active'));
      chip.classList.add('active');
    });
  });
}

function applyInspect() {
  const active = el.inspectBody.querySelector('.platform-chip.active');
  if (active) {
    // 确保下拉框有该选项
    let opt = [...el.platform.options].find(o => o.value === active.dataset.p);
    if (!opt) {
      opt = document.createElement('option');
      opt.value = active.dataset.p;
      opt.textContent = active.dataset.p;
      el.platform.appendChild(opt);
    }
    el.platform.value = active.dataset.p;
  }
  el.inspectModal.classList.remove('show');
  toast('已应用到配置');
}

async function pull() {
  const args = collectArgs();
  if (!args.image) { toast('请先填写镜像引用', true); return; }
  if (state.busy) return;
  state.busy = true;
  el.pullBtn.disabled = true;
  el.cancelBtn.disabled = false;
  el.inspectBtn.disabled = true;
  setStatus('运行中', 'running');
  resetProgress();
  logLine(`开始拉取 ${args.image}`, 'info');

  try {
    const result = await invoke('pull_image', { args });
    setStatus('完成', 'done');
    el.stageText.textContent = '任务完成';
    el.totalFill.style.width = '100%';
    el.totalPct.textContent = '100%';
    logLine(`完成：${result.output}`, 'ok');
  } catch (e) {
    setStatus('失败', 'error');
    el.stageText.textContent = '任务失败';
    logLine('任务失败：' + e, 'error');
    toast('拉取失败：' + e, true);
  } finally {
    state.busy = false;
    el.pullBtn.disabled = false;
    el.cancelBtn.disabled = true;
    el.inspectBtn.disabled = false;
  }
}

async function cancel() {
  try {
    await invoke('cancel_task');
    toast('已发送取消信号，已下载字节会保留以便续传');
    logLine('收到取消请求，正在安全停止…', 'warn');
  } catch (e) {
    toast('取消失败：' + e, true);
  }
}

async function reveal() {
  if (!state.lastResult?.output) { toast('暂无产物', true); return; }
  try { await invoke('reveal_path', { path: state.lastResult.output }); }
  catch (e) { toast('打开失败：' + e, true); }
}
async function copyCmd() {
  const cmd = state.lastResult?.hint || '';
  if (!cmd) { toast('暂无命令', true); return; }
  try { await navigator.clipboard.writeText(cmd); toast('命令已复制'); }
  catch { toast(cmd.slice(0, 80)); }
}

async function pickOutput() {
  // 目录选择走系统对话框：这里用一个简易输入提示（Tauri 未启用 dialog 插件时保持零依赖）
  toast('可直接输入完整路径，例如 D:\\images\\alpine.tar.gz');
}

// ---------------------------------------------------------------------------
// 初始化
// ---------------------------------------------------------------------------
async function init() {
  try {
    const v = await invoke('app_version');
    el.versionChip.textContent = 'v' + v;
  } catch {}
  try {
    const dir = await invoke('default_output_dir');
    el.output.placeholder = `留空则生成到 ${dir}`;
  } catch {}

  // 监听后端事件
  await listen('dt-event', (e) => handleEvent(e.payload));

  // 绑定事件
  el.inspectBtn.addEventListener('click', inspect);
  el.pullBtn.addEventListener('click', pull);
  el.cancelBtn.addEventListener('click', cancel);
  el.revealBtn.addEventListener('click', reveal);
  el.copyCmdBtn.addEventListener('click', copyCmd);
  el.pickOutput.addEventListener('click', pickOutput);
  el.inspectClose.addEventListener('click', () => el.inspectModal.classList.remove('show'));
  el.inspectApply.addEventListener('click', applyInspect);
  el.inspectModal.addEventListener('click', (e) => {
    if (e.target === el.inspectModal) el.inspectModal.classList.remove('show');
  });
  el.clearLog.addEventListener('click', () => { el.log.innerHTML = ''; });
  el.themeToggle.addEventListener('click', () => {
    document.body.classList.toggle('light');
    toast(document.body.classList.contains('light') ? '亮色主题' : '深色主题');
  });

  // 快捷键：Ctrl+Enter 开始
  document.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !state.busy) pull();
  });
}

init();
