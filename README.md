# 1516客情管理

面向公司内网小团队的项目客情管理网站。项目经理打开工作台，就能按项目和负责人查看今天要联系谁、哪些承诺已逾期、哪些高风险需要协调。记录客户反馈时，可以一并登记承诺和安排回访。周复盘时，点开一项承诺就能追溯原始反馈、历次延期和客户确认依据。

[官网产品页](https://www.1516.cloud/products/crm) · [内网部署、备份与恢复](docs/operations.md)

![工作台汇总两个虚构项目的待处理事项和沟通日程](docs/workspace.png)

截图中的门店和仓配项目、人员及反馈均为虚构示例。新安装的工作台从空项目列表开始。

## 在本机试用

准备 Git、Bash、OpenSSL、curl、Docker Engine 和 Docker Compose 2.23.1 或更高版本。以下命令在本机启动 Rust 应用和 PostgreSQL 16，使用独立的 `crm-test` 项目。请只录入测试数据。

```bash
git clone https://github.com/1516Cloudy/1516Crm.git
cd 1516Crm
```

首次运行时生成随机密码。命令会拒绝覆盖已有的 `.env.test`。

```bash
(
  set -euo pipefail
  set -o noclobber
  umask 077
  db_admin=$(openssl rand -hex 32)
  db_app=$(openssl rand -hex 32)
  bootstrap=$(openssl rand -hex 24)
  {
    printf 'POSTGRES_PASSWORD=%s\n' "$db_admin"
    printf 'CRM_DB_PASSWORD=%s\n' "$db_app"
    printf 'CRM_ADMIN_USERNAME=admin\nCRM_ADMIN_PASSWORD=%s\n' "$bootstrap"
    printf 'CRM_SECURE_COOKIE=false\nCRM_PORT=15161\n'
  } > .env.test
)
```

启动服务并检查数据库连接。

```bash
docker compose -p crm-test --env-file .env.test up -d --build --wait
curl -fsS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:15161/health
```

返回 `200` 后，在浏览器打开 [本机工作台](http://127.0.0.1:15161/)，用 `admin` 和 `.env.test` 中的 `CRM_ADMIN_PASSWORD` 登录。首次启动会自动执行数据库迁移，仅在账号表为空时创建管理员。保留 `.env.test` 以便下次启动，修改这个文件不会重置已有账号的密码。

### 使用本机 Rust 和 PostgreSQL

如已有 Rust 1.85 或更新版本和 PostgreSQL，可在仓库根目录直接运行。准备一个独立的空数据库，连接角色需能在该库的 `public` 模式中建表和视图。在 Bash 提示下输入完整的 PostgreSQL 连接串和首次管理员密码（8 至 256 位），输入内容不会回显。

```bash
(
  set -eu
  read -rsp 'PostgreSQL 连接串 ' DATABASE_URL
  printf '\n'
  read -rsp '首次管理员密码 ' CRM_ADMIN_PASSWORD
  printf '\n'
  export DATABASE_URL CRM_ADMIN_PASSWORD
  export CRM_ADMIN_USERNAME=admin BIND_ADDR=127.0.0.1:15160 CRM_SECURE_COOKIE=false
  cargo run --locked
)
```

访问 [本机工作台](http://127.0.0.1:15160/)，按 `Ctrl+C` 停止。仅本机 HTTP 试用时关闭安全 Cookie。正式内网部署使用 HTTPS，保留默认的 `CRM_SECURE_COOKIE=true`。

## 从第一条计划到周复盘

1. **新建项目。** 管理员在「账号管理」开通团队账号，在「项目与客户」新建项目，选定项目经理和时区。单人试用时可选自己。指定其他人后，请切换到项目经理账号继续操作。管理员也需要加入项目才能看到业务记录。
2. **安排沟通。** 项目经理在「项目与客户」添加成员，在「客户关键人」登记两位店长和负责验收的运营总监。进入「沟通计划与记录」，选择两位店长安排一次交班对账演示。
3. **记录反馈。** 负责人打开计划，选择「记录沟通」，填写实际时间和店长发现的跨班退款差异。勾选「同时登记承诺」和「同时安排回访」，约定交付差异清单，并安排与运营总监复核。临时沟通也可直接登记。
4. **跟进承诺和风险。** 发出清单后，在「承诺跟进」将状态改为「待客户确认」。收到回执后，填写确认人、日期、结论和邮件或纪要索引，再确认完成。若分歧影响验收，可从沟通详情登记高风险，填写影响、处置人、应对动作和复查日。
5. **保存复盘。** 项目经理在「每周复盘」核对明细、填写结论并保存。选中已保存的周报即可导出 CSV。周报保留当时的内容，点击其中一项可查看最新进展。

项目成员可查看已加入项目的记录，登记沟通并处理本人负责的计划、承诺和风险。成员离开前，项目经理需将其负责的关键人和未结事项移交。项目仍有待沟通计划、未结承诺或未关闭风险时无法归档。归档后记录只读。

## 提醒与统计

- **提醒只在站内显示。** 可在「我的工作台」按项目、负责人和类别筛选。关闭网站后没有推送。沟通频率供安排回访时参考，系统不会自动创建周期计划。
- **日期按项目时区计算。** 计划日过后仍待沟通的事项算漏跟进。近期到期包含今天至第 7 天，截止日次日仍未结的承诺算逾期。「待客户确认」会持续提醒，到期临近或已逾期时归入对应期限分类。
- **每周从周一到周日。** 已沟通按实际时间统计，下周计划按计划日期统计。逾期承诺、漏跟进和高风险按保存时的未结状态统计。项目经理取消承诺时需填写依据，取消与完成分别统计。

## 构建与测试

使用 Rust 1.85 或更高版本。单元测试无需运行数据库。模板、静态资源和迁移随程序编译，构建产物为 `target/release/crm1516`。

```bash
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release
```

接口验收需要 Python 3.9 或更高版本和系统时区数据。下面的脚本会在上面的本机测试实例中新增账号和项目，验证跨项目权限、重复提交、延期与确认、周报快照、CSV、交接和归档。只加载自己生成的测试配置。

```bash
(
  set -eu
  source .env.test
  export CRM_ADMIN_USERNAME CRM_ADMIN_PASSWORD
  CRM_TEST_URL=http://127.0.0.1:15161 python3 tests/acceptance.py
)
```

浏览器验收可选。以下命令使用 Python 3.11 和 Playwright，在同一测试实例中分别用 Chromium 与 WebKit 跑通电脑和手机界面，核对周报导出、历史回查及多标签页退出。每个浏览器都会新增一个虚构项目。

```bash
(
  set -eu
  python3.11 -m venv target/browser-tests
  source target/browser-tests/bin/activate
  python -m pip install playwright
  python -m playwright install chromium webkit
  source .env.test
  export CRM_ADMIN_USERNAME CRM_ADMIN_PASSWORD
  CRM_TEST_URL=http://127.0.0.1:15161 python tests/browser.py chromium webkit
)
```

试用结束后运行 `docker compose -p crm-test --env-file .env.test down` 停止服务。数据库卷会保留，下次直接执行启动命令即可。

## 技术取舍与试点范围

Rust 服务使用 Axum、Tokio 和 Askama，浏览器用原生 JavaScript 处理表单、筛选和搜索。SQLx 管理 PostgreSQL 迁移和事务。账号、成员关系及操作日志使用关系表，项目内的业务记录和周报按项目保存在 JSONB 中。同一项目的写入依次执行，一次沟通及其关联任务在同一事务中保存。

工作台一次加载当前账号有权查看的项目记录。历史记录越多，加载和保存的开销越大。建议先选两个项目试用一周，手工录入有效关键人和未结事项，核对负责人、期限及数量。当前未提供 Excel 批量导入、统一登录或企业微信、钉钉通知。

**正式试点请使用独立数据库和内网 HTTPS 入口。** 本机示例关闭了安全 Cookie，不能直接用于团队部署。请按[运维手册](docs/operations.md)启用 `CRM_SECURE_COOKIE=true`，配置反向代理、每日加密备份并演练隔离恢复。两个项目各完成一次周复盘，核对权限、导出、交接与恢复结果后，再决定是否扩大使用范围。

界面图标来自 Tabler Icons，见[许可说明](docs/Tabler-LICENSE)。
