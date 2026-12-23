"""Run against a disposable local CRM database. This test creates projects and accounts."""

from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta
from http.cookiejar import CookieJar
from io import StringIO
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import HTTPCookieProcessor, Request, build_opener
from uuid import uuid4
from zoneinfo import ZoneInfo
import csv
import json
import os
import secrets
import unittest


class Client:
    def __init__(self, origin):
        self.origin = origin
        self.http = build_opener(HTTPCookieProcessor(CookieJar()))
        self.csrf = ''

    def request(self, path, body=None, *, status=200, csrf=None):
        headers = {}
        payload = None
        if body is not None:
            payload = json.dumps(body).encode()
            headers['Content-Type'] = 'application/json'
            headers['Origin'] = self.origin
            headers['X-CSRF-Token'] = self.csrf if csrf is None else csrf
        req = Request(self.origin + path, payload, headers)
        try:
            response = self.http.open(req, timeout=10)
        except HTTPError as err:
            response = err
        with response:
            text = response.read().decode('utf-8-sig')
            if response.status != status:
                raise AssertionError(f'{path} expected {status}, got {response.status}: {text[:120]}')
            if text and response.headers.get_content_type() == 'application/json':
                return json.loads(text)
            return text

    def state(self):
        return self.request('/api/state')

    def login(self, username, password):
        self.request('/api/login', {'username': username, 'password': password})
        state = self.state()
        self.csrf = state['csrf']
        self.id = state['me']['id']
        return self

    def act(self, action, project_id=None, *, expect=200, **fields):
        data = {'action': action, 'request_id': str(uuid4()), **fields}
        if project_id:
            data['project_id'] = project_id
        return self.request('/api/action', data, status=expect)


class Acceptance(unittest.TestCase):
    def test_project_workflow(self):
        url = os.environ['CRM_TEST_URL'].rstrip('/')
        parsed = urlsplit(url)
        self.assertIn(parsed.hostname, ('127.0.0.1', 'localhost', '::1'))
        self.assertIn(parsed.scheme, ('http', 'https'))
        self.assertFalse(parsed.path or parsed.query or parsed.fragment)
        admin = Client(url)
        admin.request('/api/state', status=401)
        admin.login(os.getenv('CRM_ADMIN_USERNAME', 'admin'), os.environ['CRM_ADMIN_PASSWORD'])
        admin.request('/api/action', {}, csrf='wrong', status=403)
        suffix = uuid4().hex[:10]

        def account(role):
            username = f'{role}-{suffix}'
            password = secrets.token_urlsafe(24)
            admin.act('user_add', username=username, name=username, password=password, admin=False)
            return Client(url).login(username, password)

        pm, member = account('pm'), account('member')
        timezone = 'Asia/Shanghai'
        now = datetime.now(ZoneInfo(timezone))
        today = now.date()
        yesterday = str(today - timedelta(days=1))
        next_monday = str(today + timedelta(days=7 - today.weekday()))
        project = dict(customer='验收客户', stage='试运行', goal='验收退款场景', target=next_monday,
                       escalation='退款差异', coordinator='运营总监', timezone=timezone)
        admin.act('project_add', name=f'门店试点-{suffix}', manager_id=pm.id, **project)
        other_name = f'独立项目-{suffix}'
        admin.act('project_add', name=other_name, manager_id=admin.id, **project)
        other = next(p['id'] for p in admin.state()['projects'] if p['name'] == other_name)
        first, = pm.state()['projects']
        pid = first['id']
        self.assertEqual(first['today'], str(today))
        self.assertNotIn(pid, [p['id'] for p in admin.state()['projects']])
        self.assertNotIn(other_name, json.dumps(pm.state(), ensure_ascii=False))
        admin.act('contact_add', pid, name='越权录入', owner=pm.id, expect=403)
        pm.act('archive', other, expect=403)
        pm.act('member_add', pid, id=member.id)
        admin.act('user_status', id=member.id, active=False, expect=400)
        member.act('contact_add', pid, name='越权录入', owner=member.id, expect=403)
        member.act('report_save', pid, week=str(today), conclusion='越权复盘', expect=403)

        def data():
            return pm.state()['projects'][0]['data']

        def reminders():
            return {item['category']: item['id'] for item in pm.state()['dashboard']}

        for name in ['一店店长', '二店店长', '运营总监']:
            pm.act('contact_add', pid, name=name, owner=member.id, roles='验收')
        contacts = [c['id'] for c in data()['contacts']]
        plan = dict(contacts=contacts[:2], date=yesterday, channel='线下',
                    goal='演示交班对账', owner=member.id)
        pm.act('plan_add', pid, **plan)
        plan_id = reminders()['missed']
        member.act('plan_reschedule', pid, id=plan_id, date=str(today), reason='客户改期')
        self.assertEqual(reminders(), {'today': plan_id})
        self.assertEqual(data()['plans'][0]['original'], yesterday)

        # One failed nested form must leave the plan and all related records untouched.
        feedback = dict(plan_id=plan_id, actual=now.strftime('%Y-%m-%dT%H:%M'),
                        contacts=contacts[:2], channel='线下', feedback='=1+1', next='复核退款',
                        promise=dict(title='差异清单', due=yesterday, owner=member.id, standard='总监确认'),
                        followup=dict(plan, contacts=contacts[2:], date=next_monday, goal='确认清单'))
        before = data()
        member.act('communicate', pid, **dict(feedback, followup=dict(plan, contacts=[])), expect=400)
        self.assertEqual(data(), before)
        with ThreadPoolExecutor(max_workers=2) as pool:
            key = str(uuid4())
            futures = [pool.submit(member.act, 'communicate', pid, request_id=key, **feedback)
                       for _ in range(2)]
            for future in futures:
                future.result()
        saved = data()
        comm, = saved['communications']
        promise, = saved['promises']
        _, followup = saved['plans']
        self.assertEqual(comm['plan_id'], plan_id)
        self.assertEqual(followup['source'], comm['id'])
        self.assertEqual(promise['source'], comm['id'])
        member.act('communicate', pid, request_id=key, **dict(feedback, feedback='参数变化'), expect=409)
        ref = promise['id']
        member.act('promise_update', pid, id=ref, status='待客户确认', progress='已发送')
        member.act('promise_close', pid, id=ref, date=str(today), expect=400)
        member.act('promise_cancel', pid, id=ref, reason='自行取消', expect=403)
        self.assertEqual(reminders(), {'overdue': ref})
        risk = dict(source=comm['id'], level='高', fact='退款差异', impact='影响验收', response='核对账目')
        member.act('risk_add', pid, **risk, owner=member.id, expect=400)
        member.act('risk_add', pid, **risk, review=str(today), expect=400)
        member.act('risk_add', pid, **risk, review=str(today), owner=member.id)
        risk_id = reminders()['high']
        pm.act('archive', pid, expect=400)

        pm.act('report_save', pid, week=str(today), conclusion='核对延期并安排复查')
        report, = data()['reports']
        self.assertEqual(report['items'], pm.state()['projects'][0]['preview'])
        self.assertCountEqual([r['category'] for r in report['items']], ['done', 'next', 'overdue', 'high'])
        export = f"/api/projects/{pid}/reports/{report['id']}/csv"
        member.request(export, status=403)
        admin.request(export, status=403)
        snapshot = pm.request(export)
        rows = list(csv.DictReader(StringIO(snapshot)))
        self.assertEqual(len(rows), len(report['items']) + 1)
        self.assertIn("'=1+1", [r['事项'] for r in rows])
        member.act('promise_delay', pid, id=ref, due=str(today), reason='待收件回执')
        updated = data()['promises'][0]
        self.assertEqual(updated['original'], yesterday)
        self.assertIn('待收件回执', updated['history'][-1]['detail'])
        self.assertEqual(reminders(), {'soon': ref, 'high': risk_id})
        self.assertEqual(data()['reports'][0], report)

        pm.act('member_remove', pid, id=member.id, expect=400)
        pm.act('member_remove', pid, id=member.id, replacement=pm.id)
        self.assertEqual(member.state()['projects'], [])
        self.assertEqual(member.state()['dashboard'], [])
        historical = pm.state()['projects'][0]['preview']
        done, = [item for item in historical if item['category'] == 'done']
        self.assertEqual(done['owner'], f'member-{suffix}')
        member.act('promise_delay', pid, id=ref, due=next_monday, reason='离开项目', expect=403)
        for item in pm.state()['dashboard']:
            self.assertEqual(item['owner'], pm.id)
        admin.act('user_status', id=member.id, active=False)
        member.request('/api/state', status=401)
        pm.act('risk_close', pid, id=risk_id, result='确认差异已清零')
        pm.act('promise_close', pid, id=ref, confirmer='运营总监', date=str(today),
               conclusion='清单完整', evidence='验收纪要 01')
        pm.act('plan_cancel', pid, id=followup['id'], reason='已提前确认')
        self.assertFalse(reminders())
        pm.act('archive', pid)
        self.assertTrue(pm.state()['projects'][0]['archived'])
        pm.act('contact_add', pid, name='归档后写入', owner=pm.id, expect=400)
        self.assertEqual(pm.request(export), snapshot)
        pm.request('/api/logout', {})
        pm.request('/api/state', status=401)
        admin.request('/api/logout', {})


if __name__ == '__main__':
    unittest.main()
