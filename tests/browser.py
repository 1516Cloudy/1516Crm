"""Optional browser tests against a disposable local CRM, using the acceptance.py environment.

Install Playwright and its browsers, then run python3 tests/browser.py [chromium webkit].
Each run leaves one new project per browser in the test database.
"""

import csv
import io
import os
import sys
from datetime import datetime, timedelta
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit
from uuid import uuid4
from zoneinfo import ZoneInfo

from playwright.sync_api import Error, Page, expect, sync_playwright

DESKTOP = {"width": 1392, "height": 938}
PHONE = {"width": 390, "height": 844}


def local_origin():
    url = os.environ["CRM_TEST_URL"].rstrip("/")
    parsed = urlsplit(url)
    if (
        parsed.scheme not in ("http", "https")
        or parsed.hostname not in ("127.0.0.1", "localhost", "::1")
        or parsed.username is not None
        or parsed.password is not None
        or parsed.path
        or parsed.query
        or parsed.fragment
    ):
        raise ValueError("CRM_TEST_URL must be a local HTTP(S) origin")
    return url


def sign_in(page: Page, url: str):
    page.goto(url)
    form = page.locator("#signin")
    expect(form).to_be_visible()
    # Playwright's diagnostic call log for a failed fill may include the input value.
    try:
        form.locator("[name=username]").fill(os.getenv("CRM_ADMIN_USERNAME", "admin"))
        form.locator("[name=password]").fill(os.environ["CRM_ADMIN_PASSWORD"])
    except Error:
        raise RuntimeError("Could not fill sign-in fields") from None
    form.locator("[type=submit]").click()
    expect(page.locator("#workspace")).to_be_visible()


def workflow(page: Page, artifacts: Path, engine: str):
    loc = page.locator
    form = loc("dialog[open] #edit")
    project = f"门店系统试点 · {engine} {uuid4().hex[:10]}"
    today = datetime.now(ZoneInfo("Asia/Shanghai")).date()

    def date(days):
        return str(today + timedelta(days=days))

    def snap(stage):
        for element in loc("html, dialog[open], dialog[open] .dialog-body").all():
            assert element.evaluate("e => e.scrollWidth <= e.clientWidth + 2"), stage
        if engine == "webkit" and page.viewport_size == PHONE:
            for select in form.locator("label select:visible").all():
                assert select.bounding_box()["height"] >= 40, stage
        page.screenshot(
            path=artifacts / f"{stage}.png",
            animations="disabled",
            mask=[loc("#profile, #edit select:visible")],
        )

    def nav(key):
        menu = loc('header [data-action="menu"]')
        if menu.is_visible():
            menu.click()
        link = loc(f'nav a[href="#{key}"]')
        link.click()
        expect(link).to_have_attribute("aria-current", "page")

    def act(action):
        base = "dialog[open]" if loc("dialog").is_visible() else "#page"
        loc(f'{base} [data-action="{action}"]').first.click()

    def item(kind, text, base="#page"):
        return loc(f'{base} [data-action="detail"][data-kind="{kind}"]').filter(has_text=text)

    def field(name):
        return form.locator(f'[name="{name}"]')

    def fill(**values):
        for name, value in values.items():
            field(name).fill(value)

    def save(action):
        assert form.evaluate("f => f.checkValidity()"), action
        with page.expect_response("**/api/state") as state_response:
            with page.expect_response("**/api/action") as action_response:
                form.locator("button[type=submit]").click()
            reply = action_response.value
            assert reply.ok, (action, reply.status)
            assert reply.request.post_data_json["action"] == action
        assert state_response.value.ok
        expect(loc("dialog")).to_be_hidden()

    def download(stage):
        with page.expect_download() as event:
            loc('#page a[href$="/csv"]').click()
        file = artifacts / f"{stage}.csv"
        event.value.save_as(file)
        return file.read_bytes()

    next_monday = date(7 - today.weekday())
    goal = "演示交班对账"
    feedback = "店长反馈跨班退款未显示"
    title = "发送退款差异清单"
    followup = "与运营总监复核清单"
    update = "已发送差异清单，等待运营总监确认"
    reason = "双方同意补齐跨班明细后核对"
    conclusion = "本周待确认退款差异，下周跟进验收"
    evidence = "纪要编号 SC-106"
    risk = "交班退款汇总不一致"

    # Scope every check to a fresh project, including on a nonempty database.
    nav("projects")
    act("project_add")
    fill(
        name=project,
        customer="星河连锁",
        target=next_monday,
        stage="试运行",
        goal="验证门店退款场景",
        coordinator="周经理",
        escalation="验收未通过",
    )
    expect(field("timezone")).to_have_value("Asia/Shanghai")
    save("project_add")
    expect(loc("#project-select option:checked")).to_have_text(project)
    nav("contacts")
    for name, job in [("林一", "一店店长"), ("杨二", "二店店长"), ("周敏", "运营总监")]:
        act("contact_add")
        fill(name=name, position=job, roles="试点与验收", frequency="每周一次")
        save("contact_add")
        expect(item("contact", name)).to_have_count(1)
    nav("plans")
    act("plan_add")
    expect(field("date")).to_have_value(date(0))
    fill(channel="现场沟通", goal=goal)
    for n in (0, 1):
        field("contacts").nth(n).check()
    save("plan_add")
    expect(item("plan", goal)).to_have_count(1)

    # Record feedback, a promise and a callback with different participants on mobile.
    page.set_viewport_size(PHONE)
    nav("home")
    expect(loc('[data-key="today"] b')).to_have_text("1")
    snap("phone-home")
    loc(".task[data-kind=plan]").filter(has_text=goal).click()
    act("communicate")
    assert field("actual").input_value().startswith(date(0))
    expect(form.locator('[name="contacts"]:checked')).to_have_count(2)
    fill(feedback=feedback, next="补齐跨班数据")
    snap("phone-feedback")
    form.locator("[data-linked-task=promise]").check()
    fill(
        **{
            "promise.title": title,
            "promise.due": date(-1),
            "promise.standard": "运营总监确认清单完整",
        }
    )
    form.locator("[data-linked-task=followup]").check()
    fill(**{"followup.date": next_monday, "followup.goal": followup, "followup.channel": "电话"})
    for n in (0, 1):
        field("followup.contacts").nth(n).uncheck()
    assert not form.evaluate("f=>f.checkValidity()")
    field("followup.contacts").nth(2).check()
    snap("phone-linked")
    save("communicate")
    expect(loc('[data-key="today"] b')).to_have_text("0")
    expect(loc('[data-key="overdue"] b')).to_have_text("1")
    item("promise", title).click()
    act("promise_update")
    field("status").select_option("待客户确认")
    fill(progress=update)
    snap("phone-update")
    save("promise_update")
    expect(item("promise", title)).to_contain_text("待客户确认")

    # Verify links in both directions and the required fields for a high risk.
    page.set_viewport_size(DESKTOP)
    nav("plans")
    act("all_months")
    expect(item("plan", goal)).to_contain_text("已完成")
    expect(item("plan", followup)).to_contain_text("周敏")
    loc("[data-tab=communication]").click()
    expect(item("communication", feedback)).to_have_count(1)
    item("communication", feedback).click()
    for needle in ("林一", "杨二", goal, title, followup):
        expect(loc("dialog")).to_contain_text(needle)
    act("risk_add")
    assert field("source").input_value()
    field("level").select_option("高")
    fill(fact=risk)
    assert not form.evaluate("f=>f.checkValidity()")
    fill(impact="可能影响验收", response="逐笔对账", review=date(1))
    save("risk_add")
    nav("home")
    expect(loc('[data-key="high"] b')).to_have_text("1")
    snap("desktop-home")

    # Save the overdue promise and compare the CSV with the on-screen report.
    nav("reports")
    expect(loc(".report-row")).to_have_count(4)
    act("report_save")
    fill(conclusion=conclusion)
    save("report_save")
    expect(loc(".report-note")).to_contain_text(conclusion)
    report_id = loc("#report").input_value()
    assert report_id
    snap("desktop-report")
    original = download("snapshot")
    rows = list(csv.DictReader(io.StringIO(original.decode("utf-8-sig"))))
    index = {r["分类"]: r for r in rows}
    assert len(rows) == 5 and set(index) == {"复盘结论", "已沟通", "逾期承诺", "下周计划", "高风险"}
    assert index["逾期承诺"]["状态"] == "待客户确认" and index["逾期承诺"]["日期"] == date(-1)
    assert feedback in index["逾期承诺"]["详情"] and update in index["逾期承诺"]["详情"]
    assert index["复盘结论"]["事项"] == conclusion and index["下周计划"]["事项"] == followup

    # Move the deadline to today, then record the customer confirmation.
    item("promise", title).click()
    act("promise_delay")
    fill(due=date(0), reason=reason)
    save("promise_delay")
    nav("home")
    expect(loc('[data-key="overdue"] b')).to_have_text("0")
    expect(loc('[data-key="soon"] b')).to_have_text("1")
    item("promise", title).click()
    act("promise_close")
    fill(confirmer="周敏", conclusion="清单完整，同意通过")
    assert not form.evaluate("f=>f.checkValidity()")
    fill(evidence=evidence)
    save("promise_close")
    expect(loc('[data-key="soon"] b')).to_have_text("0")
    expect(item("promise", title)).to_have_count(0)

    # The snapshot stays unchanged and opens the current record and its history.
    nav("reports")
    expect(item("promise", title)).to_contain_text("已完成")
    loc("#report").select_option(report_id)
    expect(item("promise", title)).to_contain_text("待客户确认")
    expect(item("promise", title)).to_contain_text(date(-1))
    assert download("after-close") == original
    item("promise", title).click()
    for needle in (evidence, reason, feedback, "已完成", date(0), date(-1)):
        expect(loc("dialog")).to_contain_text(needle)
    snap("desktop-history")
    item("communication", feedback, "dialog[open]").click()
    expect(loc("dialog")).to_contain_text(followup)
    act("close")

    # Logging out must also clear a second tab without any action in that tab.
    other = page.context.new_page()
    other.goto(page.url)
    other.locator("#project-select").select_option(label=project)
    other.locator('.report-row[data-kind="promise"]').filter(has_text=title).click()
    expect(other.locator("dialog[open]")).to_contain_text(evidence)
    page.bring_to_front()
    loc("[data-action=logout]").click()
    expect(loc("#signin")).to_be_visible()
    expect(other.locator("#signin")).to_be_visible(timeout=10000)
    expect(other.locator("#workspace")).to_be_hidden()
    expect(other.locator("dialog")).to_be_hidden()
    for selector in ("dialog", "#page", "#profile", "#scope"):
        expect(other.locator(selector)).to_be_empty()
    other.close()


def main():
    engines = sys.argv[1:] or ["chromium"]
    if set(engines) - {"chromium", "webkit"}:
        raise SystemExit("Usage: python3 tests/browser.py [chromium webkit]")
    origin = local_origin()
    with sync_playwright() as playwright:
        for engine in engines:
            with TemporaryDirectory(prefix="crm-browser-") as folder:
                browser = getattr(playwright, engine).launch(headless=True)
                try:
                    # Deliberately use a browser timezone different from the project timezone.
                    context = browser.new_context(
                        viewport=DESKTOP,
                        timezone_id="America/Los_Angeles",
                        locale="zh-CN",
                        accept_downloads=True,
                    )
                    errors = []
                    context.on("weberror", lambda event: errors.append(event))
                    page = context.new_page()
                    sign_in(page, origin)
                    workflow(page, Path(folder), engine)
                    assert not errors, f"{len(errors)} JavaScript errors"
                    print(engine, browser.version, "OK")
                finally:
                    browser.close()


if __name__ == "__main__":
    main()
