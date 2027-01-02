"""Synthetic aggregate fixture for the same authenticated batch pipe as keyboard data."""
import json
from uuid import uuid4
from navigation import pipe


def submit(c, day, n=1):
    counts = [0] * 24
    pastes = [0] * 24
    counts[9], counts[13] = 14 * n, 8 * n
    pastes[9], pastes[16] = 4 * n, 10 * n
    apps = {
        'msedge': ([8, 2, 0, 3, 0, 0], [1, 1, 0, 0, 0, 0]),
        'explorer': ([0, 0, 4, 0, 0, 0], [0, 0, 2, 0, 0, 0]),
        'pagedesk': ([1, 0, 0, 0, 0, 0], [1, 0, 0, 0, 0, 0]),
        'pagedesk|合成排版助手': ([4, 0, 0, 0, 0, 0], [2, 0, 0, 1, 0, 0]),
        'code': ([0, 0, 0, 0, 0, 0], [4, 0, 0, 0, 1, 1]),
    }
    data = dict(date=day, copyHours=counts, pasteHours=pastes,
                apps={name:dict(copies=[x*n for x in a],pastes=[x*n for x in b])
                      for name,(a,b) in apps.items()},
                characters=1234*n, images=2*n, files=11*n, inferred=6*n,
                history=4*n, favorites=2*n, slots=n, plain=3*n, batches=n,
                drops=n, taken=11*n)
    record = dict(session=uuid4().hex, sequence=1, day=day, clipboard=data)
    payload = json.dumps(record).encode()
    assert pipe(c, payload) == b'\1'
    assert pipe(c, payload) == b'\1', 'lost acknowledgements must not double count'
    return data


def check(c, day, n, device=''):
    query = f'/api/activity/clipboard?start={day}&end={day}'
    if device:
        query += '&device=' + device
    days = c.get(query)['days']
    if not n:
        assert not days
        return
    assert len(days) == 1 and days[0]['date'] == day
    item = days[0]
    assert sum(item['copyHours']) == 22*n and sum(item['pasteHours']) == 14*n
    assert item['apps']['msedge']['copies'][1] == 2*n
    assert item['apps']['code']['pastes'][4] == n
    assert item['apps']['pagedesk|合成排版助手']['copies'][0] == 4*n
    assert item['apps']['pagedesk']['copies'][0] == n
    assert item['batches'] == n and item['taken'] == 11*n and item['files'] == 11*n
