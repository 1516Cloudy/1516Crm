# 1516客情管理内网部署与恢复

官网展示产品介绍。客户资料、账号和项目记录留在公司内网。除密钥生成步骤外，以下命令在 Linux 主机的仓库根目录执行，使用 Bash、Docker Engine、Docker Compose 2.23.1 或更新版本、OpenSSL 和 curl。加密备份使用 age。生产、验收和恢复演练分别使用独立的 Compose 项目、口令和数据卷。

## 初次部署

1. 用独立的随机值填写 `.env`。下方命令会拒绝覆盖已有文件。也可以复制 `.env.example` 后由密码管理器填写。`CRM_DB_PASSWORD` 会拼入数据库连接串，请使用随机十六进制串。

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
    printf 'CRM_SECURE_COOKIE=true\nCRM_PORT=15160\n'
  } > .env
)
```

2. 使用固定项目名 `crm-prod` 启动。数据库仅在 Compose 网络中可见，应用仅向宿主机 `127.0.0.1:15160` 发布。首次启动会创建独立的 `crm` 数据库角色，应用用该角色迁移表结构。数据库数据保存在 `crm-prod_pgdata` 卷。

```bash
docker compose -p crm-prod config --quiet
docker compose -p crm-prod up -d --build --wait
docker compose -p crm-prod ps
curl -fsS http://127.0.0.1:15160/health
```

3. 配置下方 HTTPS 代理再登录。将首次管理员密码保存在受控密码库，登录成功后把 `.env` 中的 `CRM_ADMIN_PASSWORD=` 留空，运行 `docker compose -p crm-prod up -d --force-recreate --no-deps --wait app`。管理员只在账号表为空时创建，重启不会重置密码。修改已有数据库口令时须同步变更 PostgreSQL 角色密码与 `.env`，单改文件无法更新数据库。

`.env`、容器环境和完整的 Compose 配置包含凭据。限制主机及 Docker 访问权限，检查配置用 `config --quiet`。启动异常时查看 `docker compose -p crm-prod logs --tail=60 app db`，排查端口、磁盘空间、数据库角色和迁移状态。保留原卷，避免执行 `down -v`。

## HTTPS 入口

以下 Nginx 示例适用于同机代理。换成内网域名及证书路径，限制网络入口到公司内网或 VPN。保留浏览器的 `Host` 及非标准端口，应用会与 `Origin` 核对。日志不采集请求正文、Cookie 或认证头。

```nginx
server {
    listen 443 ssl;
    server_name crm.intranet.example;
    ssl_certificate     /etc/nginx/tls/crm.crt;
    ssl_certificate_key /etc/nginx/tls/crm.key;

    location / {
        proxy_pass http://127.0.0.1:15160;
        proxy_set_header Host $http_host;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Forwarded-For $remote_addr;
    }
}
```

运行 `nginx -t` 后重载代理，检查 `https://crm.intranet.example/health` 返回 200，未登录访问 `/api/state` 返回 401。通过 HTTPS 登录，创建两个试点项目，分别授权项目经理和成员，验证未授权的管理员看不到业务记录。

只在可信本机的 HTTP 测试环境中使用 `CRM_SECURE_COOKIE=false`。为测试新建 `.env.test`，使用独立凭据和 `CRM_PORT=15161`。示例中的验收脚本会新增账号和项目。

```bash
docker compose -p crm-test --env-file .env.test up -d --build --wait
(
  set -a
  source .env.test
  set +a
  CRM_TEST_URL=http://127.0.0.1:15161 python3 tests/acceptance.py
)
docker compose -p crm-test --env-file .env.test down
```

只加载自行生成、可信的环境文件。使用真实业务数据前，核对两个试点的关键人、负责人、待办和期限。每个项目完成一次周复盘，验证移交、历史周报、CSV 和隔离恢复后再扩大使用范围。

## 每日加密备份

在隔离的恢复主机上，请管理员在仓库外创建 `/secure` 目录，将所有者设为恢复账号，目录权限设为 `0700`。用恢复账号生成 age 密钥，妥善保管私钥及离线副本。只将公钥文件 `/secure/recipients.txt` 复制到备份主机的 `/etc/crm/recipients.txt`。私钥和备份始终保存在仓库外，实际环境配置不得提交到 Git。

```bash
(
  set -euo pipefail
  set -o noclobber
  umask 077
  age-keygen -o /secure/crm-recovery.key
  age-keygen -y /secure/crm-recovery.key > /secure/recipients.txt
)
```

将下面的脚本交给每日定时任务，设置工作目录为生产仓库根目录，并把 `/mnt/crm-backups` 配为独立的受控存储挂载点。`pg_dump` 使用一致性快照，排除登录会话，直接把数据流交给 age 加密。只有两步都成功，文件才获得正式名称。

```bash
#!/usr/bin/env bash
set -euo pipefail
umask 077
destination=/mnt/crm-backups
mountpoint -q "$destination"
stamp=$(date -u +%Y%m%dT%H%M%SZ)
partial=$(mktemp "$destination/.crm-XXXXXXXX")
trap 'rm -f "$partial"' EXIT
docker compose -p crm-prod exec -T db pg_dump -U crm -d crm \
  --format=custom --exclude-table-data=public.sessions \
  | age --encrypt -R /etc/crm/recipients.txt > "$partial"
test -s "$partial"
mv "$partial" "$destination/crm-$stamp.dump.age"
```

监控定时任务退出状态和最近成功备份时间，记录对应的 Git 提交号、数据库主版本和保留周期。每次升级前另做一次备份。备份包含账号哈希和业务信息，仍须限制读取权限。

## 隔离恢复演练

在隔离主机检出备份对应的提交。准备 `.env.drill`，使用全新的数据库密码，`CRM_PORT=15162`，`CRM_ADMIN_PASSWORD=` 留空。使用新项目名和空卷，先启动数据库。命令中的备份和私钥路径请换成本次演练文件。首次恢复之后再次演练时，更换项目名，避免复用已有卷。

```bash
set -euo pipefail
drill=(docker compose -p crm-drill --env-file .env.drill)
"${drill[@]}" up -d --wait db
age --decrypt -i /secure/crm-recovery.key /secure/crm-backup.dump.age \
  | "${drill[@]}" exec -T db pg_restore -U crm -d crm \
      --single-transaction --exit-on-error --no-owner --no-privileges
"${drill[@]}" exec -T db psql -X -U crm -d crm -v ON_ERROR_STOP=1 <<'SQL'
SELECT count(*) AS restored_sessions FROM sessions;
SELECT id, jsonb_array_length(data->'contacts') AS contacts,
       jsonb_array_length(data->'communications') AS communications,
       jsonb_array_length(data->'plans') AS plans,
       jsonb_array_length(data->'promises') AS promises,
       jsonb_array_length(data->'risks') AS risks,
       jsonb_array_length(data->'reports') AS reports
FROM projects ORDER BY id;
SELECT count(*) AS broken_sources
FROM projects p, LATERAL jsonb_array_elements(
    (p.data->'plans') || (p.data->'promises') || (p.data->'risks')
) AS task(item)
WHERE task.item->>'source' <> '' AND NOT EXISTS (
    SELECT FROM jsonb_array_elements(p.data->'communications') AS comm(item)
    WHERE comm.item->>'id' = task.item->>'source'
);
SQL
"${drill[@]}" up -d --build --wait app
curl -fsS http://127.0.0.1:15162/health
```

`restored_sessions` 和 `broken_sources` 应为 0。对照备份时点核对每个项目数量，用恢复前已有的账号登录隔离站点，抽查一条周报、对应的原始反馈、延期理由和确认依据。记录耗时及差异。核对完运行 `"${drill[@]}" down`，依照内部数据保留规则处理演练卷和备份文件。

## 升级和回退

1. 先在隔离环境用生产备份演练，核对数据库迁移和权限。准备上一个 Git 提交、可运行镜像及恢复文件。保留原 `.env` 和项目名。
2. 将入口切到维护页，执行 `docker compose -p crm-prod stop app` 暂停写入。完成一次备份并核对后，在新提交的工作目录用同一份环境配置执行 `docker compose -p crm-prod up -d --build --wait`。
3. 验证健康检查、登录、工作台和历史周报，确认项目授权正确，再恢复内网访问。若仅应用异常且表结构兼容，在旧提交的工作目录以同一项目名和配置重新构建启动旧版。
4. 若迁移不兼容，保留故障卷，在独立项目和空卷中用旧提交及升级前备份恢复，核验后切换反向代理。若已恢复过写入，应先备份故障库，核对并补录备份时点以后的新增和更新。退回 Excel 试点时由各项目经理导出周报，另行核对期间的关键人、计划、确认和风险明细，确认交接后再恢复原表登记。
