const taskList = document.querySelector("#tasks-list");
const toast = document.querySelector("#toast");
let toastTimer;

const stageNames = {
  resolved: "旧版链接记录",
  imported: "已导入",
  analyzing: "正在分析",
  analyzed: "分析完成",
  rendering: "正在渲染",
  ready: "成片就绪",
  packaging: "正在准备发布包",
  packaged: "已打包 · 待上传",
  legacy_publishing: "旧版发布任务",
  legacy_submitted: "旧版发布记录",
  failed: "处理失败",
};
const platforms = [["douyin", "抖音"], ["wechat_channels", "视频号"], ["bilibili", "B站"], ["baijiahao", "百家号"], ["toutiao", "头条"], ["kuaishou", "快手"], ["xiaohongshu", "小红书"], ["tomato_video", "番茄视频"]];

function escapeHtml(value) {
  return String(value ?? "").replace(/[&<>"']/g, (char) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[char]);
}

function showToast(message, isError = false) {
  toast.textContent = message;
  toast.style.background = isError ? "#8b4f43" : "#282a24";
  toast.classList.add("visible");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toast.classList.remove("visible"), 3800);
}

async function api(path, options = {}) {
  const response = await fetch(path, options);
  const payload = await response.json().catch(() => ({ error: response.status === 413 ? "上传文件过大。" : `请求失败 (${response.status})` }));
  if (!response.ok || payload.error) throw new Error(payload.error || `请求失败 (${response.status})`);
  return payload;
}

function shortDate(value) {
  try { return new Intl.DateTimeFormat("zh-CN", { month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" }).format(new Date(value)); }
  catch { return ""; }
}

function sourceLinks(task) {
  if (!task.douyin) return "";
  const info = task.douyin;
  const href = `/api/tasks/${encodeURIComponent(task.id)}/source`;
  return `<div class="source-links">
    <span>${Number(info.width)} × ${Number(info.height)} · ${Number(info.duration_seconds).toFixed(2)} 秒 · ${(info.size / 1048576).toFixed(2)} MiB</span>
    <a href="${href}" target="_blank" rel="noopener">预览原视频 ↗</a>
    <a href="${href}" download="douyin-${escapeHtml(info.video_id)}.mp4">下载原视频 ↓</a>
  </div>`;
}

const tasksById = new Map();
const busyStage = stage => ["analyzing", "rendering", "packaging"].includes(stage);
const statements = [["none","无标注"], ["ai_generated","AI 生成"], ["fiction","虚构演绎"], ["marketing","营销推广"], ["personal_opinion","个人观点"], ["repost","转载"], ["self_made_no_repost","自制禁转载"]];

function captionText({title, description, tags}) {
  return [title.trim(), description.trim(), tags.map(tag => `#${tag}`).join(" ")].filter(Boolean).join("\n");
}

function metadata(form) {
  const fields = form.elements;
  const list = fields.tags.value.split(/[,，\n#＃]/).map(tag => tag.trim()).filter(Boolean);
  return { title: fields.title.value.trim(), description: fields.description.value.trim(), tags: [...new Set(list)] };
}

function packageLinks(task) {
  const m = task.publish_manifest;
  if (!m) return "";
  const base = `/api/tasks/${encodeURIComponent(task.id)}/package/`;
  const targets = platforms.filter(([code]) => m.platforms.includes(code)).map(([, name]) => name).join("、");
  const assets = [[m.video_file, "视频"], ...(m.covers || []).map(c => [c.file, c.ratio === "3x4" ? "竖封面" : "横封面"]), [m.caption_file, "文案"], ["manifest.json", "清单"]];
  return `<section class="package-result">
      <strong>已在本机打包 · 待手动上传</strong>
      <p>${shortDate(m.created_at)} · ${targets} · ${(m.covers || []).length} 张封面 · ${escapeHtml(statements.find(([id]) => id === m.creative_statement)?.[1] || m.creative_statement)}</p>
      <p class="subtle">此处仅记录本地打包结果，未查询平台发布状态。</p>
      <div class="source-links">
        ${assets.filter(([file]) => file).map(([file, label]) => `<a href="${base}${encodeURIComponent(file)}" download>${label} ↓</a>`).join("")}
        <button type="button" class="mini-button" data-action="copy-package">复制包内文案</button>
        ${m.platforms.includes("douyin") ? '<a href="https://creator.douyin.com/" target="_blank" rel="noreferrer">抖音创作者中心 ↗</a>' : ""}
      </div>
      <details><summary>核对打包内容</summary><pre>${escapeHtml(captionText(m))}</pre><code>${escapeHtml(task.package_dir)}</code></details>
    </section>`;
}

function taskCard(task) {
  const stage = task.stage;
  const busy = busyStage(stage);
  const path = task.rendered_path || task.file_path || "等待导入视频文件";
  const id = escapeHtml(task.id);
  const base = `/api/tasks/${encodeURIComponent(task.id)}`;
  const m = task.publish_manifest;
  const analysis = task.analysis;
  const card = document.createElement("article");
  card.dataset.task = task.id;
  card.className = "task-card";
  card.innerHTML = `
    <div class="task-top">
      <div class="task-index"></div>
      <div class="task-name"><strong>${escapeHtml(task.title || "未命名视频")}</strong><small>${shortDate(task.updated_at)} · ${id.slice(0, 8)}</small></div>
      <span class="status-pill ${escapeHtml(stage)}">${escapeHtml(stageNames[stage] || stage)}</span>
    </div>
    <div class="task-path" title="${escapeHtml(path)}">${escapeHtml(path)}</div>
    ${sourceLinks(task)}
    <div class="task-actions media-actions">
      ${task.file_path ? `<a href="${base}/preview" target="_blank" rel="noopener">预览${task.rendered_path ? "渲染成片" : "视频"} ↗</a>` : ""}
      <button class="mini-button primary" type="button" data-action="analyze">分析镜头</button>
      <label>阈值 <input class="threshold" type="number" min="0.05" max="0.95" step="0.01" value="${analysis?.scene_threshold ?? 0.24}" title="数值越低，对画面变化越敏感"></label>
      <label>最短秒数 <input class="minimum" type="number" min="0.25" max="10" step="0.01" value="${analysis?.min_shot_seconds ?? 0.45}"></label>
      <select class="aspect-select" aria-label="输出画幅"><option value="vertical">9:16 竖屏</option><option value="square">1:1 方形</option><option value="landscape">16:9 横屏</option></select>
      <button class="mini-button" type="button" data-action="render">渲染视频</button>
    </div>
    ${analysis ? `<details class="shot-details"><summary>镜头预览 · ${analysis.shots.length} 段 · ${Number(analysis.duration_seconds).toFixed(2)} 秒 · ${analysis.width} × ${analysis.height} · ${analysis.has_audio ? "含音轨" : "无音轨"}</summary>
      <div class="shot-grid">${analysis.shots.map(shot => `<article class="shot-card"><img loading="lazy" src="${base}/shots/${shot.index}/frame?v=${encodeURIComponent(task.updated_at)}" alt="镜头 ${shot.index} 关键帧"><div>${String(shot.index).padStart(2, "0")} · ${shot.start_seconds.toFixed(2)}–${shot.end_seconds.toFixed(2)} 秒</div></article>`).join("")}</div>
      <div class="source-links"><a href="${base}/analysis/report" target="_blank" rel="noreferrer">查看镜头分析报告 ↗</a></div></details>` : ""}
    ${coverPanel(task, busy)}
    <form class="metadata-form">
      <div class="task-details">
        <label>发布标题<input name="title" maxlength="120" required value="${escapeHtml(task.title)}"></label>
        <label>话题（逗号或 # 分隔）<input name="tags" value="${escapeHtml(task.tags.join(", "))}"></label>
        <label class="wide">发布简介<textarea name="description">${escapeHtml(task.description)}</textarea></label>
      </div>
      <div class="task-actions">
        <button class="mini-button" type="submit">保存文案</button>
        <button class="mini-button" type="button" data-action="copy">复制当前文案</button>
        <span class="draft-note" role="status"></span>
      </div>
      <div class="platform-list">${platforms.map(([code, name]) => `<label class="platform-chip"><input type="checkbox" value="${code}" ${m?.platforms.includes(code) ? "checked" : ""}>${name}</label>`).join("")}</div>
      <div class="statement-row"><label for="statement-${id}">创作声明</label><select id="statement-${id}" class="creative-statement">${statements.map(([code,name]) => `<option value="${code}" ${m?.creative_statement === code ? "selected" : ""}>${name}</option>`).join("")}</select></div>
      <label class="check-row compact"><input class="publish-rights" type="checkbox"><span>我有权在所选平台发布该视频和封面。</span></label>
      <div class="task-actions"><button type="button" class="mini-button publish" data-action="package">保存并生成本地素材包</button>
        <span class="subtle">${task.rendered_path ? "渲染成片" : "原视频"} · 当前文案 · ${task.covers.length} 张封面 · 不自动上传</span>
      </div>
    </form>
    ${packageLinks(task)}
    ${task.last_error ? `<div class="task-error">${escapeHtml(task.last_error)}</div>` : ""}`;
  card.querySelectorAll('button:not([data-action^="copy"])').forEach(button => { button.disabled = busy || !task.file_path; });
  return card;
}

function selections(card) {
  return [...card.querySelectorAll(".platform-list input:checked")].map(input => input.value);
}

function updateCard(task, { resetDraft = false, resetRights = false } = {}) {
  const old = taskList.querySelector(`[data-task="${CSS.escape(task.id)}"]`);
  const previous = tasksById.get(task.id);
  if (old && !resetDraft && previous?.updated_at === task.updated_at) return old;
  const card = taskCard(task);
  if (old) {
    const form = old.querySelector("form");
    const fresh = card.querySelector("form");
    if (old.dataset.dirty && !resetDraft) {
      for (const field of ["title", "description", "tags"]) fresh.elements[field].value = form.elements[field].value;
      card.dataset.dirty = "true";
      card.querySelector(".draft-note").textContent = "有未保存的文案";
    }
    if (!resetRights) {
      const selected = selections(old);
      card.querySelectorAll(".platform-list input").forEach(input => { input.checked = selected.includes(input.value); });
      card.querySelector(".creative-statement").value = old.querySelector(".creative-statement").value;
      card.querySelector(".publish-rights").checked = old.querySelector(".publish-rights").checked;
    }
    for (const selector of [".threshold", ".minimum", ".aspect-select"]) {
      card.querySelector(selector).value = old.querySelector(selector).value;
    }
    if (old.querySelector(".shot-details")?.open && task.analysis) card.querySelector(".shot-details").open = true;
    card.querySelector(".task-index").textContent = old.querySelector(".task-index").textContent;
    old.replaceWith(card);
  } else taskList.append(card);
  tasksById.set(task.id, task);
  return card;
}

let refreshNumber = 0;
async function refreshTasks() {
  const request = ++refreshNumber;
  const tasks = await api("/api/tasks");
  if (request !== refreshNumber) return;
  document.querySelector("#task-count").textContent = tasks.length;
  document.querySelector("#task-total").textContent = tasks.length;
  taskList.querySelector(".empty-state")?.remove();
  if (!tasks.length) {
    taskList.innerHTML = `<div class="empty-state"><h3>这里还没有任务</h3><p>导入视频后，即可选帧制作封面。</p></div>`;
    tasksById.clear();
    return;
  }
  const ids = new Set(tasks.map(task => task.id));
  for (const card of taskList.querySelectorAll(".task-card")) {
    if (!ids.has(card.dataset.task)) {
      tasksById.delete(card.dataset.task);
      card.remove();
    }
  }
  const editing = taskList.contains(document.activeElement);
  for (const [index, task] of tasks.entries()) {
    const old = taskList.querySelector(`[data-task="${CSS.escape(task.id)}"]`);
    const previous = tasksById.get(task.id);
    if (old && (old.inert || (old.contains(document.activeElement) && !busyStage(previous?.stage)))) continue;
    if (old?.dataset.dirty && previous && task.updated_at !== previous.updated_at &&
      (task.title !== previous.title || task.description !== previous.description ||
       JSON.stringify(task.tags) !== JSON.stringify(previous.tags))) {
      old.querySelector(".draft-note").textContent = "其他窗口已修改文案。请先复制草稿，再重新加载页面核对。";
      continue;
    }
    const card = updateCard(task, {resetRights: previous?.publish_manifest?.created_at !== task.publish_manifest?.created_at && !!task.publish_manifest});
    if (!editing && taskList.children[index] !== card) taskList.insertBefore(card, taskList.children[index] || null);
  }
  [...taskList.children].forEach((card,i) => { card.querySelector(".task-index").textContent = String(i+1).padStart(2,"0"); });
}

async function refreshHealth() {
  const status = document.querySelector("#server-status");
  try {
    const info = await api("/api/health");
    status.classList.remove("offline");
    status.innerHTML = "<i></i>本地服务已连接";
    if (!document.querySelector("#video-file").files.length) document.querySelector("#file-meta").textContent = `MP4 · MOV · MKV · WEBM · 最大 ${info.upload_max_mib} MiB`;
  } catch {
    status.classList.add("offline");
    status.innerHTML = "<i></i>本地服务未连接";
  }
}

document.querySelector("#resolve-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const button = event.submitter;
  button.disabled = true;
  button.textContent = "正在获取视频…";
  const result = document.querySelector("#resolve-result");
  result.classList.add("hidden");
  try {
    const task = await api("/api/resolve", {
      method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ link: document.querySelector("#video-link").value.trim(), rights_confirmed: document.querySelector("#resolve-rights").checked }),
    });
    result.innerHTML = `<strong>抖音原视频已导入</strong>${sourceLinks(task)}`;
    result.classList.remove("hidden");
    showToast("视频已保存到本机。");
    await refreshTasks();
  } catch (error) { showToast(error.message, true); }
  finally { button.disabled = false; button.innerHTML = '解析并获取视频 <span>↓</span>'; }
});

document.querySelector("#import-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const file = document.querySelector("#video-file").files[0];
  if (!file) return showToast("先选择一个视频文件。", true);
  const button = event.submitter;
  button.disabled = true;
  button.textContent = "正在导入…";
  const form = new FormData();
  form.append("file", file);
  form.append("rights_confirmed", String(document.querySelector("#import-rights").checked));
  form.append("title", document.querySelector("#import-title").value);
  form.append("description", document.querySelector("#import-description").value);
  form.append("tags", document.querySelector("#import-tags").value);
  try {
    await api("/api/import", { method: "POST", body: form });
    event.target.reset();
    document.querySelector("#file-meta").textContent = "MP4 · MOV · MKV · WEBM · 最大 2 GB";
    showToast("视频已保存到本机，并加入任务队列。 ");
    await refreshTasks();
  } catch (error) { showToast(error.message, true); }
  finally { button.disabled = false; button.innerHTML = '导入并创建工作任务 <span>→</span>'; }
});

document.querySelector("#video-file").addEventListener("change", (event) => {
  const file = event.target.files[0];
  if (!file) return;
  document.querySelector("#file-meta").textContent = `${file.name} · ${(file.size / 1024 / 1024).toFixed(1)} MiB`;
  if (!document.querySelector("#import-title").value) document.querySelector("#import-title").value = file.name.replace(/\.[^.]+$/, "");
});

const dropZone = document.querySelector("#drop-zone");
for (const name of ["dragenter", "dragover"]) dropZone.addEventListener(name, (event) => { event.preventDefault(); dropZone.classList.add("dragging"); });
for (const name of ["dragleave", "drop"]) dropZone.addEventListener(name, (event) => { event.preventDefault(); dropZone.classList.remove("dragging"); });
dropZone.addEventListener("drop", (event) => { if (event.dataTransfer.files.length) { document.querySelector("#video-file").files = event.dataTransfer.files; document.querySelector("#video-file").dispatchEvent(new Event("change")); } });

taskList.addEventListener("input", event => {
  if (!event.target.closest(".task-details")) return;
  const card = event.target.closest(".task-card");
  card.dataset.dirty = "true";
  card.querySelector(".draft-note").textContent = "有未保存的文案，打包时会一起保存";
});

async function runTaskAction(card, action) {
  const task = tasksById.get(card.dataset.task);
  const form = card.querySelector("form");
  const meta = metadata(form);
  const expected_updated_at = task.updated_at;
  const post = (route, body) => api(`/api/tasks/${encodeURIComponent(task.id)}/${route}`, {
    method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body)
  });
  try {
    if (action === "copy" || action === "copy-package") {
      await navigator.clipboard.writeText(captionText(action === "copy" ? meta : task.publish_manifest));
      return showToast(action === "copy" ? "已复制当前文案和话题。" : "已复制包内文案和话题。");
    }
    if (action === "covers") return openCoverEditor(task, saved => {
      refreshNumber++;
      updateCard(saved);
    });
    if (action === "metadata" || action === "package") {
      if (!form.reportValidity()) return;
      if (!meta.title) throw new Error("请输入标题。");
      if (meta.tags.length > 30) throw new Error("话题最多 30 个，请精简后保存。");
    }
    card.inert = true;
    let result, message;
    if (action === "metadata") {
      result = await post("metadata", { ...meta, expected_updated_at });
      message = "文案和话题已保存。";
    } else if (action === "analyze") {
      const threshold = card.querySelector(".threshold");
      const minimum = card.querySelector(".minimum");
      if (!threshold.value || !minimum.value || !threshold.validity.valid || !minimum.validity.valid)
        throw new Error("阈值范围 0.05–0.95，最短镜头范围 0.25–10 秒。");
      result = await post("analyze", {scene_threshold: threshold.valueAsNumber, min_shot_seconds: minimum.valueAsNumber});
      message = "已开始分析，完成后自动更新镜头预览。";
    } else if (action === "render") {
      result = await post("render", {aspect: card.querySelector(".aspect-select").value});
      message = "已启动渲染，完成后可预览成片。";
    } else if (action === "package") {
      const selected = selections(card);
      if (!selected.length) throw new Error("请选择发布平台。");
      if (!card.querySelector(".publish-rights").checked) throw new Error("请确认发布授权。");
      const creative_statement = card.querySelector(".creative-statement").value;
      const missing = coverSlots.filter(([ratio]) => !task.covers.some(c => c.ratio === ratio)).map(([, label]) => label);
      if (missing.length && !confirm(`缺少${missing.join("、")}封面。仍要生成本地素材包吗？`)) return;
      result = await post("publish", {platforms: selected, rights_confirmed: true, creative_statement, metadata: meta, expected_updated_at});
      if (!result.publish_manifest || result.stage !== "packaged") throw new Error(result.last_error || "未生成素材包。");
      message = "已生成本地素材包，尚未上传到平台。";
    } else return;
    refreshNumber++;
    const updated = updateCard(result, {resetDraft: ["metadata", "package"].includes(action), resetRights: action === "package"});
    if (action === "package") updated.querySelector(".package-result").scrollIntoView({block:"nearest"});
    showToast(message);
  } catch (error) { showToast(error.message, true); }
  finally { card.inert = false; }
}

taskList.addEventListener("submit", event => {
  event.preventDefault();
  runTaskAction(event.target.closest(".task-card"), "metadata");
});
taskList.addEventListener("click", event => {
  const button = event.target.closest("[data-action]");
  if (button) runTaskAction(button.closest(".task-card"), button.dataset.action);
});

document.querySelector("#refresh").addEventListener("click", () => refreshTasks().then(() => showToast("任务列表已刷新。 ")).catch((error) => showToast(error.message, true)));
document.querySelector("#refresh-tasks").addEventListener("click", () => refreshTasks().catch((error) => showToast(error.message, true)));

refreshHealth();
refreshTasks().catch((error) => showToast(error.message, true));
setInterval(() => { refreshTasks().catch(() => {}); refreshHealth(); }, 5_000);
