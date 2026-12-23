const coverSlots = [["3x4", "竖版 3:4", 1440, 1920], ["4x3", "横版 4:3", 1920, 1440]];

function coverPanel(task, busy) {
  const covers = task.covers || [];
  const previews = coverSlots.map(([ratio, label]) => {
    const cover = covers.find(c => c.ratio === ratio);
    const src = `/api/tasks/${encodeURIComponent(task.id)}/covers/${ratio}?v=${encodeURIComponent(cover?.file || "")}`;
    const photo = cover
      ? `<a href="${src}" target="_blank" rel="noopener"><img loading="lazy" src="${src}" alt="${label} 封面"></a>`
      : `<span class="empty-cover">＋</span>`;
    return `<figure>${photo}<figcaption>${label} <small>${cover ? `${Number(cover.width)} × ${Number(cover.height)}` : "未设置"}</small></figcaption></figure>`;
  }).join("");
  return `<section class="cover-panel"><div class="cover-pair">${previews}</div>
    <div><strong>发布封面 · ${covers.length}/2</strong>
    <p class="subtle">可从视频截帧，也可上传两张独立图片。已保存的封面将随视频打包。</p>
    <button type="button" class="mini-button" data-action="covers" ${busy || !task.file_path ? "disabled" : ""}>${covers.length ? "编辑封面" : "制作封面"}</button></div></section>`;
}

function openCoverEditor(task, onSaved) {
  const dialog = document.querySelector("#cover-editor");
  const video = dialog.querySelector("video");
  const status = dialog.querySelector("#editor-status");
  const save = dialog.querySelector("#save-covers");
  const slots = dialog.querySelector(".editor-slots");
  const tip = dialog.querySelector("#frame-tip");
  const url = `/api/tasks/${encodeURIComponent(task.id)}`;
  const pending = new Map();
  const controller = new AbortController();
  const { signal } = controller;
  let saving = false;
  let decoding = 0;
  const update = (message) => {
    save.disabled = saving || decoding > 0 || !pending.size;
    status.textContent = message;
  };
  dialog.querySelector("#cover-title").textContent = task.title;
  tip.textContent = "暂停后截取当前帧，或分别上传 JPG、PNG，每张最大 10 MiB。";
  video.onerror = () => { tip.textContent = "此浏览器无法播放这段视频，仍可上传图片。"; };
  const seconds = dialog.querySelector(".seek-row input");
  const fps = task.analysis?.frame_rate;
  const frameDuration = fps > 0 ? 1 / fps : 1 / 30;
  seconds.value = "0";
  const syncTime = () => {
    if (document.activeElement !== seconds) seconds.value = video.currentTime.toFixed(3);
  };
  const seek = (time) => {
    if (!Number.isFinite(video.duration) || !Number.isFinite(time)) return update("请等待视频就绪并输入有效秒数。");
    video.pause();
    video.currentTime = Math.min(Math.max(0, video.duration - 0.001), Math.max(0, time));
  };
  for (const name of ["timeupdate", "seeked"]) video.addEventListener(name, syncTime, { signal });
  dialog.querySelectorAll("[data-step]").forEach(button => {
    button.addEventListener("click", () => seek(video.currentTime + Number(button.dataset.step)*frameDuration), { signal });
    button.title = fps > 0 ? `按 ${fps} 帧/秒估算` : "未分析帧率，按 30 帧/秒估算";
  });
  dialog.querySelector("[data-seek]").addEventListener("click", () => seek(seconds.valueAsNumber), { signal });
  seconds.addEventListener("keydown", event => {
    if (event.key === "Enter") { event.preventDefault(); seconds.blur(); seek(seconds.valueAsNumber); }
  }, { signal });
  video.src = `${url}/preview?v=${encodeURIComponent(task.updated_at)}`;
  slots.innerHTML = coverSlots.map(([ratio, label]) => `
    <section data-ratio="${ratio}">
      <strong>${label}</strong>
      <div class="canvas-box"><canvas aria-label="${label}预览" hidden></canvas><span>未设置</span></div>
      <div class="crop-options" hidden><label><span></span><input type="range" min="0" max="100" value="50"></label></div>
      <small class="dimension"></small>
      <div class="slot-tools">
        <button type="button" class="mini-button" data-pick>选图片</button>
        <input type="file" accept="image/jpeg,image/png" hidden>
        <button type="button" class="mini-button" data-grab="${ratio}">截当前帧</button>
        <button type="button" class="text-button" data-remove>移除</button>
      </div>
    </section>`).join("");
  update("比例匹配时保留原图。");
  for (const [ratio, label, width, height] of coverSlots) {
    const section = slots.querySelector(`[data-ratio="${ratio}"]`);
    const input = section.querySelector('[type="file"]');
    const slider = section.querySelector('[type="range"]');
    const options = section.querySelector(".crop-options");
    const canvas = section.querySelector("canvas");
    const empty = section.querySelector(".canvas-box span");
    const dimension = section.querySelector(".dimension");
    const original = (task.covers || []).find(c => c.ratio === ratio);
    const remove = section.querySelector("[data-remove]");
    let source, seq = 0;
    remove.disabled = !original;
    function draw() {
      const scale = Math.min(source.width / canvas.width, source.height / canvas.height);
      const w = canvas.width * scale, h = canvas.height * scale;
      const k = Number(slider.value) / 100;
      canvas.getContext("2d").drawImage(source, (source.width - w)*k, (source.height - h)*k, w, h, 0, 0, canvas.width, canvas.height);
    }
    function display(bitmap, file, existing = false) {
      source?.close?.();
      source = bitmap;
      const exact = source.width * height === source.height * width;
      const preserve = exact && (existing || file);
      canvas.width = preserve ? source.width : width;
      canvas.height = preserve ? source.height : height;
      canvas.hidden = false;
      empty.hidden = true;
      slider.value = 50;
      options.hidden = exact;
      options.querySelector("span").textContent = source.width * height > source.height * width ? "左右取景" : "上下取景";
      dimension.textContent = `${canvas.width} × ${canvas.height}${existing ? " · 已保存" : preserve ? " · 原图" : " · 裁切"}`;
      draw();
      remove.disabled = false;
      if (!existing) {
        pending.set(ratio, preserve ? file : canvas);
        update("保存修改后，需要重新打包。");
      }
    }
    slider.oninput = draw;
    async function loadImage(file, existing = false) {
      const ticket = ++seq;
      decoding++;
      update("正在读取图片…");
      try {
        if (existing) {
          const response = await fetch(`${url}/covers/${ratio}`, { signal });
          if (!response.ok) throw new Error("未能加载已保存的封面");
          file = await response.blob();
        }
        if (file.size > 10 * 1024 * 1024) throw new Error("图片超过 10 MiB");
        const bitmap = await createImageBitmap(file);
        if (signal.aborted || ticket !== seq) return bitmap.close();
        if (bitmap.width > 6000 || bitmap.height > 6000 || bitmap.width*bitmap.height > 24000000) {
          bitmap.close();
          throw new Error("最长边限 6000 像素，总像素限 2400 万");
        }
        display(bitmap, file, existing);
      } catch (error) {
        if (!signal.aborted && ticket === seq) status.textContent = `${label} · ${error.message}`;
      } finally {
        decoding--;
        if (!signal.aborted) update(status.textContent === "正在读取图片…" && !decoding ? "比例匹配时保留原图。" : status.textContent);
      }
    }
    if (original) loadImage(null, true);
    section.querySelector("[data-pick]").onclick = () => input.click();
    input.onchange = () => {
      const file = input.files[0];
      if (file) loadImage(file);
      input.value = "";
    };
    remove.onclick = () => {
      seq++;
      source?.close?.();
      source = null;
      if (original) pending.set(ratio, null);
      else pending.delete(ratio);
      options.hidden = canvas.hidden = remove.disabled = true;
      empty.hidden = false;
      dimension.textContent = "";
      update(original ? "保存后移除此封面。" : "已撤销选择。");
    };
    dialog.addEventListener("click", (event) => {
      const target = event.target.dataset.grab;
      if (saving || (target !== ratio && target !== "both")) return;
      if (video.readyState < 2 || video.seeking) return update("请先定位到可以播放的视频画面。");
      seq++;
      video.pause();
      const frame = document.createElement("canvas");
      frame.width = video.videoWidth;
      frame.height = video.videoHeight;
      frame.getContext("2d").drawImage(video, 0, 0);
      display(frame, null);
    }, { signal });
    signal.addEventListener("abort", () => source?.close?.());
  }

  dialog.addEventListener("cancel", event => { if (saving) event.preventDefault(); }, { signal });
  dialog.querySelectorAll("[data-close]").forEach(btn => { btn.onclick = () => { if (!saving) dialog.close(); }; });
  dialog.onclose = () => {
    controller.abort();
    video.onerror = null;
    video.removeAttribute("src");
    video.load();
    slots.replaceChildren();
    save.onclick = null;
  };
  save.onclick = async () => {
    const data = new FormData();
    data.append("expected_updated_at", task.updated_at);
    saving = true;
    slots.inert = true;
    update("正在校验并保存…");
    try {
      for (const [key, item] of pending) {
        if (!item) data.append(`remove-${key}`, "true");
        else if (item instanceof HTMLCanvasElement) {
          const blob = await new Promise(resolve => item.toBlob(resolve, "image/jpeg", 0.96));
          if (!blob) throw new Error("导出封面失败");
          data.append(key, blob, `cover-${key}.jpg`);
        } else data.append(key, item);
      }
      const saved = await api(`${url}/covers`, { method: "POST", body: data });
      dialog.close();
      onSaved(saved);
      showToast("封面已保存，重新打包即可带上新封面。");
    } catch (error) { update(error.message); }
    finally {
      slots.inert = false;
      saving = false;
      update(status.textContent);
    }
  };
  dialog.showModal();
}
