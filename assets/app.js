"use strict";
const $ = (selector, root = document) => root.querySelector(selector);
const dialog = $("dialog");
const page = $("#page");
const section = () => location.hash.slice(1) || "home";
const sessions = "BroadcastChannel" in window ? new BroadcastChannel("crm1516-session") : null;
let revision = 0;
let refreshing = false;
let saving = false;
let state,
  scope = "",
  owner = "",
  category = "",
  month = "",
  tab = "",
  selectedReport = "",
  selectedDay = "",
  toastTimer;
const labels = {
  project_add: "新建项目",
  project_edit: "编辑项目",
  user_add: "开通账号",
  user_status: "更改账号状态",
  member_add: "添加成员",
  member_remove: "移交并移出",
  manager_set: "移交管理权",
  archive: "归档项目",
  contact_add: "新增关键人",
  contact_edit: "编辑关键人",
  plan_add: "安排沟通",
  plan_reschedule: "改期",
  plan_cancel: "取消计划",
  communicate: "记录沟通",
  promise_add: "新增承诺",
  promise_update: "更新进展",
  promise_delay: "登记延期",
  promise_close: "确认完成",
  promise_cancel: "取消承诺",
  risk_add: "登记风险",
  risk_edit: "更新风险",
  risk_close: "关闭风险",
  report_save: "保存复盘",
};
const categories = {
  overdue: ["逾期承诺", "alert-circle", "red"],
  missed: ["漏跟进", "clock", "orange"],
  today: ["今日沟通", "messages", "teal"],
  soon: ["近期到期", "calendar-event", "blue"],
  high: ["高风险", "alert-triangle", "red"],
  waiting: ["待客户确认", "clock", "orange"],
};
const kinds = {
  contact: "关键人",
  plan: "沟通计划",
  communication: "沟通记录",
  promise: "承诺",
  risk: "风险",
};
function esc(v) {
  return String(v ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
  );
}
const ico = (n) => `<svg class="icon" aria-hidden="true"><use href="/icons.svg#${n}"/></svg>`;
const project = (id) => state.projects.find((p) => p.id === id);
const current = () => project(scope) || state.projects[0];
const mgr = (p) => p.manager_id === state.me.id;
const person = (p, id) =>
  p.members.find((u) => u.id === id)?.name || p.data.former_members?.[id] || "已离开成员";
const people = (p, c) =>
  c.contacts.map((id) => p.data.contacts.find((r) => r.id === id)?.name).join("、");
const titleOf = (kind, i) =>
  ({ contact: i.name, plan: i.goal, communication: i.feedback, promise: i.title, risk: i.fact })[kind];
const record = (p, kind, id) => p?.data[kind + "s"]?.find((i) => i.id === id);
const closed = (i) => ["已完成", "已取消"].includes(i.status) || Boolean(i.result);
const tag = (label, tone = "") => `<span class="tag ${tone}">${esc(label)}</span>`;
const avatar = (name) => `<span class="avatar">${esc(Array.from(name)[0])}</span>`;
const empty = (text, action = "") =>
  `<div class="empty">${ico("clipboard-list")}<p>${esc(text)}</p>${action}</div>`;
const rowAttrs = (p, kind, id) =>
  `data-action="detail" data-p="${p.id}" data-kind="${kind}" data-id="${id}"`;
const button = (action, label = labels[action], icon = "", cls = "", attrs = "") =>
  `<button type="button" data-action="${action}" class="${cls}" ${attrs}>${icon ? ico(icon) : ""}${esc(label)}</button>`;
const add = (action, p, cls = "primary") =>
  button(action, labels[action], "plus", cls, p ? `data-p="${p.id}"` : "");
const option = (id, name, value) =>
  `<option value="${esc(id)}" ${id === value ? "selected" : ""}>${esc(name)}</option>`;
const cmp = (a, b) => String(a ?? "9999").localeCompare(String(b ?? "9999"));
function localTime(at, p) {
  return new Intl.DateTimeFormat("zh-CN", {
    timeZone: p.timezone,
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).format(new Date(at));
}
function shift(date, n) {
  const d = new Date(date + "T12:00:00Z");
  d.setUTCDate(d.getUTCDate() + n);
  return d.toISOString().slice(0, 10);
}
function week(date) {
  return shift(date, -((new Date(date + "T12:00:00Z").getUTCDay() + 6) % 7));
}
function chineseDate(date) {
  return new Date(date + "T12:00:00Z").toLocaleDateString("zh-CN", {
    weekday: "long",
    month: "long",
    day: "numeric",
    timeZone: "UTC",
  });
}
function toast(message) {
  const el = $("#notification");
  el.textContent = message;
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (el.hidden = true), 3500);
}
function heading(title, subtitle, buttons = "") {
  return `<div class="heading"><div><h1>${esc(title)}</h1><p>${esc(subtitle)}</p></div><div class="actions">${buttons}</div></div>`;
}
function panel(title, content, extra = "") {
  return `<section class="panel"><div class="panel-head"><h2>${esc(title)}</h2>${extra}</div>${content}</section>`;
}
function facts(rows) {
  return `<dl>${rows
    .filter((r) => r[1])
    .map(([k, v]) => `<div><dt>${esc(k)}</dt><dd>${esc(v)}</dd></div>`)
    .join("")}</dl>`;
}
function reset() {
  category = owner = month = tab = selectedReport = selectedDay = "";
}
function displayLogin() {
  revision++;
  state = null;
  $("#workspace").classList.remove("menu-open");
  $("#notification").hidden = true;
  scope = "";
  reset();
  dialog.close();
  dialog.replaceChildren();
  page.replaceChildren();
  $("#profile").replaceChildren();
  $("#scope").replaceChildren();
  $("#workspace").hidden = true;
  $("#login").hidden = false;
  $("#signin").reset();
}
if (sessions) sessions.onmessage = displayLogin;
dialog.addEventListener("close", () => {
  if (!dialog.open) dialog.replaceChildren();
});
async function api(path, body) {
  const session = state?.csrf;
  const r = await fetch(
    "/api/" + path,
    body
      ? {
          method: "POST",
          headers: { "Content-Type": "application/json", "X-CSRF-Token": state?.csrf || "" },
          body: JSON.stringify(body),
        }
      : {},
  );
  if (r.status === 401 && path !== "login") {
    if (session === state?.csrf) displayLogin();
    throw new Error("请重新登录");
  }
  const data = await r.json().catch(() => ({}));
  if (!r.ok)
    throw new Error(
      data.error || (r.status === 413 ? "内容过长，请精简后保存" : "请求失败，请稍后重试"),
    );
  return data;
}
async function refresh(background = false) {
  const ticket = ++revision;
  const fresh = await api("state");
  if (ticket !== revision) return;
  if (background && JSON.stringify(state) === JSON.stringify(fresh)) return;
  // A removed project or changed session must also disappear from open dialogs.
  const changed =
    state &&
    (state.csrf !== fresh.csrf ||
      state.projects.some((old) => {
        const next = fresh.projects.find((p) => p.id === old.id);
        return !next || next.manager_id !== old.manager_id || next.archived !== old.archived;
      }));
  if (changed) {
    dialog.close();
    dialog.replaceChildren();
    reset();
    scope = "";
  }
  state = fresh;
  if (!project(scope)) scope = "";
  if (owner && !state.projects.some((p) => p.members.some((m) => m.id === owner))) owner = "";
  render();
}
async function syncWorkspace() {
  if (!state || document.hidden || refreshing || saving) return;
  refreshing = true;
  try {
    await refresh(true);
  } catch (err) {
    if (state) toast("自动刷新失败，请检查网络连接");
  } finally {
    refreshing = false;
  }
}
document.addEventListener("visibilitychange", syncWorkspace);
window.addEventListener("focus", syncWorkspace);
window.addEventListener("pageshow", (e) => {
  if (e.persisted) syncWorkspace();
});
setInterval(syncWorkspace, 60000);
$("#signin").onsubmit = async (e) => {
  e.preventDefault();
  const f = e.currentTarget,
    submit = $("button", f),
    error = $(".error", f);
  submit.disabled = true;
  error.textContent = "";
  try {
    await api("login", Object.fromEntries(new FormData(f)));
    sessions?.postMessage("changed");
    f.reset();
    await refresh();
  } catch (err) {
    error.textContent = err.message;
  } finally {
    submit.disabled = false;
  }
};
function render() {
  if (!state) return;
  const { me, projects } = state,
    route = section();
  $("#login").hidden = true;
  $("#workspace").hidden = false;
  const adminLink = $('nav a[href="#users"]');
  adminLink.hidden = adminLink.previousElementSibling.hidden = !me.admin;
  document.querySelectorAll("nav a").forEach((a) => {
    if (a.hash === "#" + route) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  });
  $("#profile").innerHTML =
    `${avatar(me.name)}<div><strong>${esc(me.name)}</strong><small>${me.admin ? "系统管理员" : projects.some(mgr) ? "项目经理" : "项目成员"}</small></div>${button("logout", "", "logout", "plain", 'aria-label="退出登录" title="退出登录"')}`;
  const all = route === "home" || route === "projects",
    p = current();
  if (!all && route !== "users" && p) scope = p.id;
  $("#scope").innerHTML =
    route === "users"
      ? "系统管理"
      : !p
        ? "团队工作区"
        : `${ico("folders")}<select aria-label="切换项目" id="project-select">${all ? option("", "全部项目", scope) : ""}${projects.map((i) => option(i.id, i.name + (i.archived ? "（归档）" : ""), all ? scope : p.id)).join("")}</select>`;
  if (route === "users" && me.admin) page.innerHTML = accounts();
  else if (!p)
    page.innerHTML =
      heading("我的工作台", "从项目开始，安排下一次客户沟通。") +
      `<div class="panel onboarding"><img src="/crm.webp" width="132" height="132" alt=""><h2>还没有参与的项目</h2><p>${me.admin ? "新建项目时，指定自己为项目经理即可开始使用。" : "请联系项目经理，将你的账号加入项目。"}</p>${me.admin ? add("project_add") : ""}</div>`;
  else if (route === "projects") page.innerHTML = projectsView();
  else if (route === "home") page.innerHTML = dashboard();
  else {
    const views = {
      plans: plansView,
      contacts: contactsView,
      promises: promisesView,
      risks: risksView,
      reports: reportView,
    };
    if (!Object.hasOwn(views, route)) {
      location.hash = "home";
      return;
    }
    page.innerHTML =
      (p.archived ? `<div class="notice">${ico("archive")} 此项目已归档，记录仅供查看。</div>` : "") +
      views[route](p);
  }
}
function dashboard() {
  const projects = state.projects.filter((p) => !p.archived && (!scope || scope === p.id));
  const members = new Map(projects.flatMap((p) => p.members.map((m) => [m.id, m.name])));
  const tasks = state.dashboard.filter(
    (t) => (!scope || scope === t.project_id) && (!owner || owner === t.owner),
  );
  const visible = tasks
    .filter((t) => !category || t.category === category)
    .sort((a, b) => cmp(a.date, b.date));
  const keys = Object.keys(categories).filter(
    (k) => k !== "waiting" || tasks.some((t) => t.category === k) || category === k,
  );
  const stats = keys
    .map((k) => {
      const [name, icon, tone] = categories[k];
      return `<button type="button" class="metric ${tone}" data-action="category" data-key="${k}" aria-pressed="${category === k}"><span>${ico(icon)}${name}</span><b>${tasks.filter((t) => t.category === k).length}</b></button>`;
    })
    .join("");
  const pick = `<select id="owner" aria-label="按负责人筛选">${option("", "全部负责人", owner)}${[...members.entries()].map(([id, name]) => option(id, name, owner)).join("")}</select>`;
  const list = visible
    .map((t) => {
      const p = project(t.project_id),
        i = record(p, t.kind, t.id),
        [label, , tone] = categories[t.category];
      return `<button class="task" ${rowAttrs(p, t.kind, t.id)}>${tag(label, tone)}<span class="matter"><strong>${esc(t.title)}</strong><small>${esc([p.name, t.kind === "plan" ? people(p, i) : t.kind === "risk" ? i.impact : i.status].filter(Boolean).join(" · "))}</small></span><span class="assignee">${esc(person(p, t.owner))}</span><time class="${t.date < p.today ? "late" : ""}">${t.date === p.today ? "今天" : esc(t.date?.slice(5) || "—")}</time>${ico("chevron-right")}</button>`;
    })
    .join("");
  const day = projects[0]?.today || current().today;
  const agenda = projects
    .flatMap((p) =>
      p.data.plans
        .filter((i) => i.status === "待沟通" && i.date >= p.today && (!owner || owner === i.owner))
        .map((i) => ({ i, p })),
    )
    .sort((a, b) => cmp(a.i.date, b.i.date));
  const dates = Array.from({ length: 7 }, (_, n) => shift(week(day), n));
  const calendar = `<div class="week">${dates.map((d, n) => `<button data-action="day" data-date="${d}" class="${d === (selectedDay || day) ? "marked" : ""} ${agenda.some((a) => a.i.date === d) ? "event" : ""}"><small>${"一二三四五六日"[n]}</small><b>${Number(d.slice(8))}</b></button>`).join("")}</div>`;
  const upcoming = agenda
    .filter((a) => !selectedDay || a.i.date === selectedDay)
    .slice(0, 6)
    .map(
      ({ i, p }) =>
        `<button class="upcoming" ${rowAttrs(p, "plan", i.id)}><time>${i.date === p.today ? "今天" : esc(i.date.slice(5))} · ${esc(i.channel)}</time><strong>${esc(people(p, i))}</strong><small>${esc(i.goal)}</small></button>`,
    )
    .join("");
  const extra = projects.length
    ? button("plan_add", undefined, "calendar-plus") +
      button("communicate", undefined, "plus", "primary")
    : "";
  return (
    heading("我的工作台", `${chineseDate(day)}　·　${projects.length} 个在办项目`, extra) +
    `<section class="metrics">${stats}</section><div class="columns">${panel(category ? categories[category][0] : "待处理事项", list || empty("当前条件下没有待办事项"), `<div class="actions">${category ? button("category", "全部", "", "plain", 'data-key=""') : ""}${pick}</div>`)}${panel("沟通日程", calendar + (upcoming || empty(selectedDay ? "当天没有待沟通的计划" : "还没有安排沟通")) + `<a href="#plans" class="more">查看沟通计划 ${ico("arrow-right")}</a>`, selectedDay ? button("day", "全部", "", "plain", 'data-date=""') : `<small>${day.slice(0, 7)}</small>`)}</div><p class="legend">近期到期包含今天至第 7 天的承诺。各项目按当地日期计算。</p>`
  );
}
function accounts() {
  return (
    heading("账号管理", "项目经理在项目内分配成员，账号权限与项目授权分别管理。", add("user_add")) +
    panel(
      "团队账号",
      state.users
        .map(
          (u) =>
            `<div class="member">${avatar(u.name)}<div><strong>${esc(u.name)}</strong><small>${esc(u.username)}</small></div>${tag(u.admin ? "管理员" : "成员")}${!u.active ? tag("已停用", "red") : ""}${u.id !== state.me.id ? button("user_status", u.active ? "停用" : "启用", "", "plain", `data-id="${u.id}"`) : tag("本人", "teal")}</div>`,
        )
        .join(""),
    )
  );
}
function projectsView() {
  return (
    heading(
      "项目与客户",
      "查看项目目标、交接责任人和管理团队成员。",
      state.me.admin ? add("project_add") : "",
    ) +
    state.projects
      .filter((p) => !scope || p.id === scope)
      .map((p) => {
        const edit = mgr(p) && !p.archived,
          attr = `data-p="${p.id}"`;
        const actions = `<div class="actions">${p.archived ? tag("已归档") : tag(p.stage || "进行中", "teal")}${button("enter", "进入项目", "arrow-up-right", "plain", attr)}</div>`;
        const members = p.members
          .map(
            (m) =>
              `<div class="member">${avatar(m.name)}<div><strong>${esc(m.name)}</strong><small>${esc(m.username)}</small></div>${m.id === p.manager_id ? tag("项目经理", "teal") : edit ? `<div class="actions">${button("manager_set", undefined, "", "plain", `${attr} data-id="${m.id}"`)}${button("member_remove", undefined, "", "plain danger", `${attr} data-id="${m.id}"`)}</div>` : ""}</div>`,
          )
          .join("");
        return panel(
          p.name,
          `<div class="project-info"><div>${facts([
            ["客户单位", p.customer],
            ["阶段目标", p.goal],
            ["目标日期", p.target],
            ["项目时区", p.timezone],
            ["升级条件", p.escalation],
            ["协调人", p.coordinator],
          ])}${edit ? `<div class="actions">${button("project_edit", undefined, "pencil", "", attr)}${button("archive", undefined, "archive", "", attr)}</div>` : ""}</div><div>${members}${edit ? button("member_add", undefined, "user-plus", "plain", attr) : ""}</div></div>`,
          actions,
        );
      })
      .join("")
  );
}
function summary(p, kind, i) {
  const who = person(p, i.owner);
  let subtitle,
    status,
    tone = "",
    date = "";
  switch (kind) {
    case "contact":
      subtitle = [i.position, i.roles, i.frequency].filter(Boolean).join(" · ") || "暂未填写职责";
      status = "";
      break;
    case "communication":
      subtitle = people(p, i) + " · " + i.channel;
      status = "已沟通";
      tone = "teal";
      date = i.actual.slice(0, 16).replace("T", " ");
      break;
    case "plan":
      subtitle = people(p, i) + " · " + i.channel;
      status = i.status;
      date = i.date;
      if (!closed(i) && date < p.today) {
        tone = "red";
        status = "漏跟进";
      }
      break;
    case "promise":
      subtitle = i.progress || i.standard;
      status = i.status;
      date = i.due;
      if (!closed(i)) {
        tone =
          date < p.today || i.status === "受阻" ? "red" : i.status === "待客户确认" ? "orange" : "blue";
        if (date < p.today) status = "逾期 · " + status;
      }
      break;
    case "risk":
      subtitle = i.result || i.impact || i.response;
      status = i.result ? "已关闭" : i.level + "风险";
      tone = i.result ? "" : { 高: "red", 中: "orange", 低: "teal" }[i.level];
      date = i.review ? "复查 " + i.review : "";
      break;
  }
  return `<button class="line" ${rowAttrs(p, kind, i.id)}>${kind === "contact" ? avatar(i.name) : ""}<span class="matter"><strong>${esc(titleOf(kind, i))}</strong><small>${esc(subtitle)}</small></span><span class="assignee">${esc(who)}</span>${date ? `<time>${esc(date)}</time>` : ""}${status ? tag(status, tone) : ""}${ico("chevron-right")}</button>`;
}
function rows(p, kind, items, text = "还没有记录") {
  return items.map((i) => summary(p, kind, i)).join("") || empty(text);
}
function contactsView(p) {
  return (
    heading("客户关键人", p.customer, mgr(p) && !p.archived ? add("contact_add", p) : "") +
    panel(
      `关键人 · ${p.data.contacts.length}`,
      rows(p, "contact", p.data.contacts, "请由项目经理添加客户关键人"),
    )
  );
}
function tabs(options) {
  return `<div class="tabs">${Object.entries(options)
    .map(([key, label], n) =>
      button("tab", label, "", tab === key || (!tab && !n) ? "chosen" : "", `data-tab="${key}"`),
    )
    .join("")}</div>`;
}
function plansView(p) {
  const view = tab === "communication" ? "communication" : "plan";
  const monthKey = month || p.today.slice(0, 7);
  const day = (i) => i.date || i.actual;
  const items = p.data[view + "s"]
    .filter((i) => monthKey === "all" || day(i).startsWith(monthKey))
    .sort((a, b) => cmp(day(a), day(b)) * (view === "plan" ? 1 : -1));
  return (
    heading("沟通计划与记录", p.name, p.archived ? "" : add("plan_add", p, "") + add("communicate", p)) +
    `<div class="controls">${tabs({ plan: "沟通计划", communication: "实际沟通" })}<div class="actions"><input aria-label="按月筛选" type="month" id="month" value="${monthKey === "all" ? "" : esc(monthKey)}">${button("all_months", monthKey === "all" ? "本月" : "所有月份", "", "plain")}</div></div>` +
    panel(`${kinds[view]} · ${items.length}`, rows(p, view, items, "所选月份暂无记录"))
  );
}
function registerView(p, kind, name, sub) {
  const items = p.data[kind + "s"]
    .filter((i) => tab === "all" || closed(i) === (tab === "closed"))
    .sort((a, b) => cmp(a.due || a.review, b.due || b.review));
  return (
    heading(name, sub, p.archived ? "" : add(kind + "_add", p)) +
    `<div class="controls">${tabs({ open: "未结事项", closed: "已结束", all: "全部" })}</div>` +
    panel(`${kinds[kind]} · ${items.length}`, rows(p, kind, items, "这里没有符合条件的事项"))
  );
}
function promisesView(p) {
  return registerView(p, "promise", "承诺跟进", "待客户确认的承诺仍计入未结事项。");
}
function risksView(p) {
  return registerView(p, "risk", "风险管理", "按客户反馈登记事实和影响，安排处置与复查。");
}
function reportView(p) {
  const reports = p.data.reports.slice().reverse(),
    r = reports.find((i) => i.id === selectedReport);
  const items = r ? r.items : p.preview,
    start = r ? r.week : week(p.today);
  const titles = {
    done: "已沟通",
    completed: "已完成承诺",
    overdue: "逾期承诺",
    missed: "漏跟进",
    high: "高风险",
    open: "其他未结承诺",
    canceled: "取消承诺",
    next: "下周计划",
  };
  const picker = `<select aria-label="选择周报" id="report">${option("", "本周预览", selectedReport)}${reports.map((i, n) => option(i.id, `${i.week} · ${localTime(i.saved_at, p)} 保存 #${reports.length - n}`, selectedReport)).join("")}</select>`;
  const buttons = mgr(p)
    ? (r
        ? `<a class="btn" href="/api/projects/${p.id}/reports/${r.id}/csv">${ico("download")}导出 CSV</a>`
        : "") + (!p.archived ? add("report_save", p) : "")
    : "";
  const groups = Object.entries(titles)
    .map(([key, name]) => {
      const data = items.filter((i) => i.category === key);
      return `<details ${data.length ? "open" : ""}><summary>${esc(name)} <b>${data.length}</b></summary>${data.map((i) => `<button class="report-row" ${rowAttrs(p, i.kind, i.id)}><span class="matter"><strong>${esc(i.title)}</strong><small>${esc([i.date, i.owner, i.status].filter(Boolean).join(" · "))}</small><span class="detail-text">${esc(i.detail)}</span></span>${ico("chevron-right")}</button>`).join("")}</details>`;
    })
    .join("");
  return (
    heading("每周复盘", `${p.name} · ${p.timezone}`, buttons) +
    panel(
      `${start} 至 ${shift(start, 6)}`,
      `<div class="report-note">${r ? `<strong>${esc(r.author)} 的复盘结论</strong><p>${esc(r.conclusion)}</p><small>下方保留保存时的明细，点击可查看记录的最新进展。</small>` : `<p>已沟通按实际时间统计，逾期承诺、漏跟进和高风险按当前未结状态统计。</p>`}</div>${groups}`,
      picker,
    )
  );
}
function modal(title, body) {
  dialog.innerHTML =
    `<div class="dialog-head"><h2 id="dialog-title">${esc(title)}</h2>${button("close", "", "x", "plain", 'aria-label="关闭"')}</div>` +
    body;
  if (!dialog.open) dialog.showModal();
  dialog.scrollTop = 0;
}
function detail(p, kind, i) {
  const manager = mgr(p),
    editable = !p.archived && (manager || i.owner === state.me.id);
  const action = (k, primary = false) =>
    button(
      k,
      labels[k],
      "",
      primary ? "primary" : "",
      `data-p="${p.id}" data-kind="${kind}" data-id="${i.id}"`,
    );
  const link = (k, id, caption) => {
    const obj = record(p, k, id);
    return obj ? `<h3>${esc(caption)}</h3>${summary(p, k, obj)}` : "";
  };
  let properties = [],
    related = "",
    actions = "";
  if (kind === "contact") {
    properties = [
      ["姓名", i.name],
      ["职务", i.position],
      ["角色", i.roles],
      ["决策范围", i.scope],
      ["主要顾虑", i.concerns],
      ["期望结果", i.expectations],
      ["沟通频率", i.frequency],
    ];
    const history = p.data.communications
      .filter((c) => c.contacts.includes(i.id))
      .sort((a, b) => cmp(b.actual, a.actual));
    related = `<h3>沟通历史</h3>${rows(p, "communication", history, "尚未登记沟通")}`;
    if (!p.archived)
      actions =
        action("plan_add", true) + action("communicate") + (manager ? action("contact_edit") : "");
  } else if (kind === "plan") {
    properties = [
      ["沟通目标", i.goal],
      ["关键人", people(p, i)],
      ["沟通方式", i.channel],
      ["状态", i.status],
      ["计划日期", i.date],
      ["原定日期", i.original],
    ];
    related = link(
      "communication",
      p.data.communications.find((c) => c.plan_id === i.id)?.id,
      "实际沟通",
    );
    if (editable && !closed(i))
      actions = action("communicate", true) + action("plan_reschedule") + action("plan_cancel");
  } else if (kind === "communication") {
    properties = [
      ["实际时间", i.actual.slice(0, 16).replace("T", " ")],
      ["关键人", people(p, i)],
      ["沟通方式", i.channel],
      ["客户反馈", i.feedback],
      ["下一步", i.next],
    ];
    related = link("plan", i.plan_id, "原沟通计划");
    for (const k of ["promise", "plan", "risk"]) {
      const items = p.data[k + "s"].filter((a) => a.source === i.id);
      if (items.length) related += `<h3>关联${kinds[k]}</h3>` + rows(p, k, items);
    }
    if (!p.archived) actions = action("promise_add", true) + action("plan_add") + action("risk_add");
  } else if (kind === "promise") {
    properties = [
      ["交付内容", i.title],
      ["状态", i.status],
      ["原定期限", i.original],
      ["当前期限", i.due],
      ["完成标准", i.standard],
      ["进展", i.progress],
    ];
    const c = i.confirmation;
    if (c)
      properties.push(
        ["确认人", c.confirmer],
        ["确认日期", c.date],
        ["结论", c.conclusion],
        ["凭证索引", c.evidence],
      );
    if (editable && !closed(i))
      actions =
        action("promise_update", true) +
        action("promise_delay") +
        action("promise_close") +
        (manager ? action("promise_cancel") : "");
  } else if (kind === "risk") {
    properties = [
      ["风险事实", i.fact],
      ["风险等级", i.level],
      ["影响", i.impact],
      ["应对动作", i.response],
      ["复查日期", i.review],
      ["处理结果", i.result],
    ];
    if (editable && !closed(i)) actions = action("risk_edit", true) + action("risk_close");
  }
  const history = i.history?.length
    ? `<h3>变更历史</h3><ol class="history">${i.history
        .slice()
        .reverse()
        .map(
          (h) =>
            `<li><small>${esc(h.actor)} · ${esc(localTime(h.at, p))}</small><p>${esc(h.detail)}</p></li>`,
        )
        .join("")}</ol>`
    : "";
  properties.push([kind === "risk" ? "处置人" : "负责人", person(p, i.owner)]);
  modal(
    kinds[kind] + "详情",
    `<div class="dialog-body"><small>${esc(p.name)}</small>${facts(properties)}${link("communication", i.source, "原始反馈")}${related}${history}</div>${actions ? `<footer>${actions}</footer>` : ""}`,
  );
}
function search() {
  modal(
    "搜索记录",
    '<div class="dialog-body"><input type="search" id="query" autofocus placeholder="搜索授权项目内的关键人、反馈、计划、承诺和风险" aria-label="搜索授权项目"><div id="results"></div></div>',
  );
  const input = $("#query");
  input.focus();
  input.oninput = () => {
    const q = input.value.trim().toLowerCase();
    let html = "";
    if (q)
      for (const p of state.projects) {
        let matches = "";
        for (const kind of Object.keys(kinds)) {
          const found = p.data[kind + "s"].filter((i) =>
            [
              titleOf(kind, i),
              i.progress,
              i.standard,
              i.next,
              i.position,
              i.response,
              i.impact,
              i.roles,
              i.scope,
              i.contacts && people(p, i),
              person(p, i.owner),
            ].some((t) => t?.toLowerCase().includes(q)),
          );
          if (found.length) matches += rows(p, kind, found);
        }
        if (matches) html += `<h3>${esc(p.name)}</h3>${matches}`;
      }
    $("#results").innerHTML = html || (q ? empty("未找到匹配的记录") : "");
  };
}

function openForm(action, { p: pid, kind, id } = {}) {
  const globalAction = ["user_add", "user_status", "project_add"].includes(action);
  let p = globalAction ? null : project(pid || scope);
  if (!globalAction && !p) {
    const active = state.projects.filter((q) => !q.archived);
    if (active.length !== 1) {
      modal(
        "选择项目",
        `<div class="dialog-body choices">${active.map((q) => button(action, q.name, "folders", "", `data-p="${q.id}"`)).join("") || empty("当前没有在办项目")}</div>`,
      );
      return;
    }
    p = active[0];
  }
  if (["plan_add", "communicate"].includes(action) && !p.data.contacts.length) {
    modal(
      "请先添加客户关键人",
      `<div class="dialog-body">${empty(`「${p.name}」还没有关键人，请由项目经理添加。`, mgr(p) ? add("contact_add", p) : "")}</div>`,
    );
    return;
  }
  const origin = kind ? record(p, kind, id) : null;
  const context = {
    me: state.me,
    users: state.users,
    source: kind === "communication" ? id : "",
    contacts: kind === "contact" ? [id] : origin?.contacts || [],
    date: action === "plan_add" ? selectedDay : "",
  };
  let item = {};
  if (["user_status", "member_remove", "manager_set"].includes(action))
    item = state.users.find((u) => u.id === id);
  else if (action === "project_edit") item = p;
  else if (origin && !action.endsWith("_add") && (action !== "communicate" || kind === "plan"))
    item = origin;
  const request_id = crypto.randomUUID();
  modal(
    labels[action],
    `<form id="edit" method="post"><div class="dialog-body">${p ? `<p class="project-label">${ico("folders")}${esc(p.name)} · ${esc(p.timezone)}</p>` : ""}<div class="fields">${fields(action, p, item, context)}</div><div class="error" role="alert"></div></div><footer>${button("close", "取消")}<button type="submit" class="primary">保存</button></footer></form>`,
  );
  const form = $("#edit");
  form.onsubmit = async (e) => {
    e.preventDefault();
    const submit = $('[type="submit"]', form),
      error = $(".error", form);
    if (submit.disabled) return;
    submit.disabled = true;
    error.textContent = "";
    const data = { ...payload(form, action, p, item), action, request_id };
    if (p) data.project_id = p.id;
    const session = state.csrf;
    saving = true;
    revision++;
    try {
      const result = await api("action", data);
      if (state?.csrf !== session) return;
      dialog.close();
      const nextState = await api("state").catch((err) => {
        toast(`已保存，请刷新页面。${err.message}`);
        return null;
      });
      if (!nextState || state?.csrf !== session || nextState.csrf !== session) return;
      state = nextState;
      let message = "已保存";
      if (action === "project_add") {
        reset();
        scope = project(result.project_id)?.id || "";
        message = scope ? "项目已创建，可以添加客户关键人" : "已创建项目，请由指定的项目经理管理";
      }
      if (action === "archive") {
        reset();
        scope = "";
        message = "项目已归档";
      }
      if (action === "report_save") selectedReport = project(p.id)?.data.reports.at(-1)?.id || "";
      if (action === "communicate")
        message = ["已记录沟通", data.promise && "登记承诺", data.followup && "安排回访"]
          .filter(Boolean)
          .join("、");
      if (section() === "plans" && ["plan_add", "plan_reschedule", "communicate"].includes(action)) {
        scope = p.id;
        tab = action === "communicate" ? "communication" : "plan";
        month = (data.actual || data.date).slice(0, 7);
      }
      if (section() === "home" && ["plan_add", "communicate"].includes(action)) {
        selectedDay = category = "";
      }
      if (["promises", "risks"].includes(section()) && action.endsWith("_add")) tab = "open";
      if (!project(scope)) scope = "";
      render();
      toast(message);
    } catch (err) {
      error.textContent = err.message;
      error.scrollIntoView({ block: "nearest" });
    } finally {
      saving = false;
      submit.disabled = false;
    }
  };
}
function navigate() {
  $("#workspace").classList.remove("menu-open");
  dialog.close();
  reset();
  render();
  window.scrollTo(0, 0);
}
window.addEventListener("hashchange", navigate);
document.addEventListener("change", (e) => {
  const v = e.target.value;
  switch (e.target.id) {
    case "project-select":
      scope = v;
      reset();
      break;
    case "owner":
      owner = v;
      category = "";
      break;
    case "month":
      month = v;
      break;
    case "report":
      selectedReport = v;
      break;
    default:
      return;
  }
  render();
});
document.addEventListener("click", async (e) => {
  const link = e.target.closest('a[href^="#"]');
  if (link) {
    $("#workspace").classList.remove("menu-open");
    return;
  }
  const el = e.target.closest("[data-action]");
  if (!el || !state) return;
  const { action, p: pid, id, kind, key, date } = el.dataset;
  const p = project(pid);
  try {
    switch (action) {
      case "menu":
        $("#workspace").classList.toggle("menu-open");
        return;
      case "refresh":
        el.disabled = true;
        try {
          await refresh();
          toast("已刷新");
        } finally {
          el.disabled = false;
        }
        return;
      case "logout":
        await api("logout", {});
        sessions?.postMessage("logout");
        displayLogin();
        location.hash = "home";
        return;
      case "close":
        dialog.close();
        return;
      case "search":
        search();
        return;
      case "detail":
        detail(p, kind, record(p, kind, id));
        return;
      case "enter":
        scope = pid;
        location.hash = p.archived ? "plans" : "home";
        return;
      case "category":
        category = category === key ? "" : key;
        break;
      case "day":
        selectedDay = selectedDay === date ? "" : date;
        break;
      case "tab":
        tab = el.dataset.tab;
        break;
      case "all_months":
        month = month === "all" ? "" : "all";
        break;
      default:
        if (Object.hasOwn(labels, action)) openForm(action, el.dataset);
        return;
    }
    render();
  } catch (err) {
    toast(err.message);
  }
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") $("#workspace").classList.remove("menu-open");
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k" && state && !dialog.open) {
    e.preventDefault();
    search();
  }
});
refresh().catch((err) => {
  displayLogin();
  if (err.message !== "请重新登录") $("#signin .error").textContent = err.message;
});
