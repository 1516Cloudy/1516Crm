// The form contains only editable values. Ownership, membership and workflow
// transitions are validated again by the server inside the project transaction.
(() => {
  "use strict";

  const html = (value) => esc(String(value ?? ""));
  const note = (message) => `<small class="wide">${html(message)}</small>`;
  const userOptions = (users) =>
    users.filter((user) => user.active).map((user) => [user.id, `${user.name}（${user.username}）`]);
  const datalist = (name, values) =>
    `<datalist id="${name}">${values.map((v) => `<option value="${html(v)}"></option>`).join("")}</datalist>`;

  function field(name, label, options = {}) {
    const {
      value = "",
      required = false,
      wide = false,
      hint = "",
      type = "text",
      choices,
      attrs = "",
    } = options;
    const common = `name="${name}" ${required ? "required" : ""} ${attrs}`;
    const placeholder = hint ? `placeholder="${html(hint)}"` : "";
    let control;
    if (choices) {
      const items = choices.map((choice) => {
        const [id, title] = Array.isArray(choice) ? choice : [choice, choice];
        return `<option value="${html(id)}" ${id === value ? "selected" : ""}>${html(title)}</option>`;
      });
      if (hint) items.unshift(`<option value="">${html(hint)}</option>`);
      control = `<select ${common}>${items.join("")}</select>`;
    } else if (type === "textarea") {
      control = `<textarea ${common} rows="3" ${placeholder}>${html(value)}</textarea>`;
    } else {
      control = `<input ${common} type="${type}" value="${html(value)}" ${placeholder}>`;
    }
    return `<label${wide ? ' class="wide"' : ""}>${html(label)}${required ? " *" : ""}${control}</label>`;
  }

  function area(name, label, hint, required = false, value = "", attrs = "") {
    return field(name, label, { type: "textarea", wide: true, value, required, hint, attrs });
  }
  function day(name, label, value, attrs = "", required = true) {
    return field(name, label, { type: "date", required, value, attrs });
  }
  function channel(name, value) {
    return (
      field(name, "沟通方式", {
        required: true,
        value,
        hint: "选择或输入方式",
        attrs: `list="${name}-options"`,
      }) + datalist(`${name}-options`, ["现场沟通", "电话", "视频会议", "微信", "邮件"])
    );
  }

  // Calendar fields are project-local. Avoid converting an HTML date through UTC.
  function offset(date, delta) {
    const local = new Date(`${date}T12:00`);
    local.setDate(local.getDate() + delta);
    return [
      String(local.getFullYear()).padStart(4, "0"),
      String(local.getMonth() + 1).padStart(2, "0"),
      String(local.getDate()).padStart(2, "0"),
    ].join("-");
  }
  function projectTime(p) {
    const clock = new Intl.DateTimeFormat("en-GB", {
      timeZone: p.timezone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      hourCycle: "h23",
    });
    const parts = Object.fromEntries(
      clock.formatToParts(new Date()).map(({ type, value }) => [type, value]),
    );
    return `${parts.year}-${parts.month}-${parts.day}T${parts.hour}:${parts.minute}`;
  }
  function weekLabel(date) {
    const dow = new Date(`${date}T12:00`).getDay();
    const monday = offset(date, -(dow + 6) % 7);
    return `统计周期为 ${monday} 至 ${offset(monday, 6)}。未结事项按保存时的状态统计，保存后可导出 CSV。`;
  }

  function participants(contacts, selected, name) {
    if (!contacts.length) {
      return field(name, "参与关键人", {
        wide: true,
        required: true,
        choices: [],
        hint: "请先由项目经理添加客户关键人",
      });
    }
    const checked = contacts.some((c) => selected.includes(c.id));
    const choices = contacts.map((c, i) => {
      const title = [c.name, c.position || c.roles].filter(Boolean).join(" · ");
      return `<label class="check"><input type="checkbox" name="${name}" value="${html(c.id)}" ${selected.includes(c.id) ? "checked" : ""} ${!checked && i === 0 ? "required" : ""}>${html(title)}</label>`;
    });
    return `<fieldset class="wide" data-participants><legend>参与关键人 *（可多选）</legend><div class="fields">${choices.join("")}</div></fieldset>`;
  }

  function related(p, source) {
    const items = p.data.communications;
    if (!items.length) return "";
    const options = [...items]
      .sort((a, b) => b.actual.localeCompare(a.actual))
      .map((c) => [c.id, `${c.actual.slice(0, 16).replace("T", " ")} · ${c.feedback.slice(0, 38)}`]);
    return field("source", "关联沟通", {
      choices: options,
      value: source,
      wide: true,
      hint: "不关联沟通",
    });
  }
  function linkedTask(key, title, body) {
    return `<label class="check wide"><input type="checkbox" data-linked-task="${key}">${title}</label>
      <fieldset class="wide" hidden disabled data-task-fields="${key}"><legend>${title}</legend><div class="fields">${body}</div></fieldset>`;
  }

  function projectFields(project, { users, me }) {
    const v = project || {};
    const zones = Intl.supportedValuesOf?.("timeZone") ?? [
      "Asia/Shanghai",
      "Asia/Hong_Kong",
      "Asia/Tokyo",
      "America/New_York",
      "Europe/London",
    ];
    return (
      field("name", "项目名称", {
        required: true,
        value: v.name,
        hint: "例如门店系统试点",
        attrs: 'maxlength="200"',
      }) +
      field("customer", "客户单位", {
        required: true,
        value: v.customer,
        hint: "客户单位全称",
        attrs: 'maxlength="200"',
      }) +
      field("stage", "当前阶段", { value: v.stage, hint: "例如试运行" }) +
      day("target", "目标日期", v.target) +
      area("goal", "阶段目标", "本阶段需要达成的结果", false, v.goal) +
      field("escalation", "升级条件", { value: v.escalation, hint: "什么情况下需要上级协调" }) +
      field("coordinator", "协调人", { value: v.coordinator, hint: "负责协调的同事" }) +
      (project
        ? ""
        : field("manager_id", "项目经理", {
            required: true,
            choices: userOptions(users),
            value: me.id,
          }) +
          field("timezone", "项目时区", {
            required: true,
            value: "Asia/Shanghai",
            attrs: 'list="project-zones"',
          }) +
          datalist("project-zones", ["UTC", ...zones]) +
          note("新项目仅对指定的项目经理可见。其他人员需由项目经理加入项目。"))
    );
  }

  function pending(p, uid) {
    const { contacts, plans, promises, risks } = p.data;
    const assigned = (record) => !uid || record.owner === uid;
    return [
      ...(uid ? contacts.filter(assigned).map((c) => `关键人「${c.name}」`) : []),
      ...plans.filter((x) => assigned(x) && x.status === "待沟通").map((x) => `计划「${x.goal}」`),
      ...promises
        .filter((x) => assigned(x) && !["已完成", "已取消"].includes(x.status))
        .map((x) => `承诺「${x.title}」`),
      ...risks.filter((x) => assigned(x) && !x.result).map((x) => `风险「${x.fact}」`),
    ];
  }

  window.fields = function fields(action, p, item, context) {
    const { me, users, contacts = [], source = "", date = "" } = context;
    const now = p ? projectTime(p) : "";
    const today = now.slice(0, 10);
    const owner = (key = "owner", label = "负责人") =>
      field(key, label, {
        required: true,
        choices: userOptions(p.manager_id === me.id ? p.members : [me]),
        value: item.owner || me.id,
      });
    const promise = (prefix = "") =>
      field(prefix + "title", "交付内容", {
        wide: true,
        required: true,
        hint: "具体答应客户交付什么",
      }) +
      owner(prefix + "owner") +
      day(prefix + "due", "承诺期限", date) +
      area(prefix + "standard", "完成标准", "例如运营总监确认差异清单完整", true);
    const plan = (prefix = "") =>
      day(prefix + "date", prefix ? "回访日期" : "计划日期", prefix ? "" : date || today) +
      owner(prefix + "owner") +
      channel(prefix + "channel", item.channel || "") +
      field(prefix + "goal", "沟通目标", { required: true, hint: "需要客户确认什么" }) +
      participants(p.data.contacts, item.contacts || contacts, prefix + "contacts");

    switch (action) {
      case "user_add":
        return (
          field("name", "姓名", { required: true, attrs: 'maxlength="80"', hint: "团队成员姓名" }) +
          field("username", "登录账号", {
            required: true,
            attrs: 'maxlength="64" autocomplete="off"',
            hint: "文字、数字或 -_.@",
          }) +
          field("password", "登录密码", {
            required: true,
            type: "password",
            wide: true,
            attrs: 'minlength="8" maxlength="256" autocomplete="new-password"',
            hint: "至少 8 位，请安全交给本人",
          }) +
          '<label class="check wide"><input type="checkbox" name="admin">授予系统管理员权限</label>' +
          note("管理员可以开通和停用账号、创建项目。查看业务记录仍需加入项目。")
        );
      case "user_status":
        return note(
          item.active
            ? `停用「${item.name}」后，该账号会立即退出。请先将其移出所有在办项目。`
            : `重新启用「${item.name}」后，该账号可以再次登录。`,
        );
      case "project_add":
        return projectFields(null, context);
      case "project_edit":
        return projectFields(p, context);
      case "member_add": {
        const choices = userOptions(users.filter((u) => !p.members.some((m) => m.id === u.id)));
        return (
          field("id", "新成员", {
            wide: true,
            required: true,
            choices,
            hint: choices.length ? "选择团队成员" : "暂无可添加的账号，请联系管理员",
          }) + note(`新成员将可以查看「${p.name}」的客户资料、沟通记录和周报。`)
        );
      }
      case "member_remove": {
        const work = pending(p, item.id);
        return (
          note(`移出「${item.name}」后，对方将失去本项目的访问权限。已完成事项仍保留原负责人。`) +
          (work.length
            ? note(`需移交 ${work.length} 项，包括${work.join("、")}。`) +
              field("replacement", "接手人", {
                wide: true,
                required: true,
                choices: userOptions(p.members.filter((u) => u.id !== item.id)),
                hint: "请选择项目成员",
              })
            : "")
        );
      }
      case "manager_set":
        return note(
          `确认将「${p.name}」交给${item.name}管理？移交后你将成为普通项目成员，只有新经理可以再次移交。`,
        );
      case "archive": {
        const work = pending(p);
        return work.length
          ? note(`还有 ${work.length} 项未处理，暂时无法归档。请先处理${work.join("、")}。`)
          : note(`归档「${p.name}」后，全体成员仅可查阅历史记录，无法再新增或修改业务数据。`);
      }
      case "contact_add":
      case "contact_edit":
        return (
          field("name", "姓名", { value: item.name, required: true, hint: "客户联系人姓名" }) +
          field("position", "职务", { value: item.position, hint: "例如运营总监" }) +
          field("roles", "项目角色", { value: item.roles, hint: "可填多个，如决策人、验收人" }) +
          owner("owner", "我方负责人") +
          field("scope", "决策范围", { value: item.scope, hint: "例如批准技术上线" }) +
          field("frequency", "沟通频率", { value: item.frequency, hint: "例如每两周一次" }) +
          area("concerns", "主要顾虑", "最关心的问题", false, item.concerns) +
          area("expectations", "期望结果", "希望看到的成果", false, item.expectations)
        );
      case "plan_add":
        return plan() + related(p, source);
      case "plan_reschedule":
        return (
          note(`「${item.goal}」原计划于 ${item.date} 沟通，改期后会保留日期和原因。`) +
          day("date", "新计划日期", date === item.date ? "" : date) +
          area("reason", "改期原因", "本次调整的原因", true)
        );
      case "plan_cancel":
        return (
          note(`取消「${item.goal}」后将不再提醒，历史计划会保留。`) +
          area("reason", "取消原因", "为什么不再需要此次沟通", true)
        );
      case "communicate":
        return (
          (item.id ? note(`保存反馈后将完成计划「${item.goal}」。`) : "") +
          field("actual", "实际沟通时间", {
            type: "datetime-local",
            required: true,
            value: now,
            attrs: `max="${today}T23:59"`,
          }) +
          channel("channel", item.channel || "") +
          participants(p.data.contacts, item.contacts || contacts, "contacts") +
          area("feedback", "客户反馈", "记录原始反馈与双方确认的事实", true) +
          area("next", "下一步", "接下来由谁跟进什么") +
          linkedTask("promise", "同时登记承诺", promise("promise.")) +
          linkedTask("followup", "同时安排回访", plan("followup."))
        );
      case "promise_add":
        return promise() + related(p, source);
      case "promise_update":
        return (
          note(item.title) +
          field("status", "当前状态", {
            wide: true,
            required: true,
            choices: ["未开始", "进行中", "受阻", "待客户确认"],
            value: item.status,
          }) +
          area("progress", "最新进展", "已完成的工作、阻碍或待确认事项", false, item.progress)
        );
      case "promise_delay":
        return (
          note(`「${item.title}」当前期限为 ${item.due}，原定期限为 ${item.original}。`) +
          day("due", "新期限", date > item.due ? date : "", `min="${html(offset(item.due, 1))}"`) +
          area("reason", "延期原因", "说明原因及新的约定", true)
        );
      case "promise_close":
        return (
          note(`「${item.title}」的完成标准为${item.standard}。确认完成后将从待办中移除。`) +
          field("confirmer", "客户确认人", { required: true, hint: "实际确认人姓名" }) +
          day("date", "确认日期", today, `max="${today}"`) +
          area("conclusion", "确认结论", "客户对交付结果的确认内容", true) +
          field("evidence", "邮件或纪要索引", {
            wide: true,
            required: true,
            hint: "例如邮件主题、会议纪要编号",
          })
        );
      case "promise_cancel":
        return (
          note(`「${item.title}」将单独计入已取消承诺，无法重新打开。`) +
          area("reason", "双方取消约定的依据", "双方达成一致的记录或纪要编号", true)
        );
      case "risk_add":
      case "risk_edit": {
        const high = item.level === "高";
        return (
          field("level", "风险等级", {
            choices: ["低", "中", "高"],
            required: true,
            value: item.level || "中",
            attrs: "data-risk-level",
          }) +
          owner("owner", "处置人") +
          area("fact", "风险事实", "已发生或已确认的具体情况", true, item.fact) +
          area("impact", "影响", "可能影响哪些交付或验收", high, item.impact) +
          area("response", "应对动作", "具体的处理措施", high, item.response) +
          day("review", "复查日", item.review, "", high) +
          (action === "risk_add" ? related(p, source) : "")
        );
      }
      case "risk_close":
        return (
          note(`关闭「${item.fact}」后将停止提醒，处置记录会保留。`) +
          area("result", "处理结果", "最终如何解决，谁确认了结果", true)
        );
      case "report_save": {
        const dateInWeek = date || today;
        return (
          day("week", "复盘周内任一天", dateInWeek, `max="${today}" data-review-week`) +
          `<small class="wide" data-week-label>${weekLabel(dateInWeek)}</small>` +
          area(
            "conclusion",
            "复盘结论",
            "写下本周进展、遗留问题和下周安排。保存后内容固定。",
            true,
            "",
            'maxlength="4000"',
          )
        );
      }
      default:
        throw new Error("未识别的表单操作");
    }
  };

  function requireParticipant(group) {
    const first = group.querySelector('input[type="checkbox"]');
    if (first) first.required = !group.querySelector("input:checked");
  }
  document.addEventListener("change", (event) => {
    const control = event.target;
    const form = control.form;
    if (!form) return;
    const group = control.closest("[data-participants]");
    if (group) requireParticipant(group);
    if (control.matches("[data-risk-level]")) {
      for (const key of ["impact", "response", "review"]) {
        const input = form.elements.namedItem(key);
        input.required = control.value === "高";
        const title = input.closest("label").firstChild;
        title.data = title.data.replace(/ \*$/, "") + (input.required ? " *" : "");
      }
    }
    if (control.matches("[data-review-week]")) {
      form.querySelector("[data-week-label]").textContent = control.value
        ? weekLabel(control.value)
        : "请选择复盘周内任一天。";
    }
    if (control.matches("[data-linked-task]")) {
      const kind = control.dataset.linkedTask;
      const block = form.querySelector(`[data-task-fields="${kind}"]`);
      block.hidden = block.disabled = !control.checked;
      if (kind === "followup" && control.checked && !block.dataset.initialized) {
        // Copy the current participants once. Subsequent edits are independent.
        const selected = new FormData(form).getAll("contacts");
        block.querySelectorAll('input[name="followup.contacts"]').forEach((box) => {
          box.checked = selected.includes(box.value);
        });
        const participants = block.querySelector("[data-participants]");
        if (participants) requireParticipant(participants);
        block.dataset.initialized = "yes";
      }
    }
  });

  window.payload = function payload(form, action, p, item) {
    const values = new FormData(form);
    const result = {};
    for (const [key, value] of values) {
      const [prefix, name] = key.split(".");
      const linked = prefix === "promise" || prefix === "followup";
      const obj = linked ? (result[prefix] ??= {}) : result;
      const field = linked ? name : key;
      obj[field] = field === "contacts" ? values.getAll(key) : value;
    }
    if (action === "user_add") result.admin = values.has("admin");
    if (action === "user_status") result.active = !item.active;
    if (action === "communicate" && item.id) result.plan_id = item.id;
    if (
      [
        "user_status",
        "member_remove",
        "manager_set",
        "contact_edit",
        "plan_reschedule",
        "plan_cancel",
        "promise_update",
        "promise_delay",
        "promise_close",
        "promise_cancel",
        "risk_edit",
        "risk_close",
      ].includes(action)
    )
      result.id = item.id;
    return result;
  };
})();
