"""Independent input schedules and expected physical counts, never a user trace."""
import os
from struct import pack

CASES = ("ordinary", "repeat", "injected", "dual_enter", "shortcuts", "buttons",
         "missing_up", "resume", "switch", "burst", "idle", "typing", "populated", "motion", "clock")
BUTTONS = ("leftclicks","rightclicks","middleclicks","sidebackclicks","sideforwardclicks")
DURATION_MS = 12_000


def fixture(case):
    events = bytearray()
    expected = dict(physical=0, legacy=0, repeats=0, injected=0, clicks=0, legacy_clicks=0,
                    wheel=0, distance=0)

    def put(ms, msg, a=0, b=0, data=0, flags=0):
        events.extend(pack("<6I", ms,msg,a,b,data,flags))

    def key(vk, up=False, flags=0, ms=0, scan=0):
        put(ms,257 if up else 256,vk,scan,0,flags | (128 if up else 0))

    def tap(vk, flags=0, ms=0):
        key(vk,False,flags,ms)
        key(vk,True,flags,ms)

    if case in ("ordinary","burst"):
        n = 10_000 if case=="ordinary" else 100_000
        for i in range(n):
            tap(65+i%26)
        expected.update(physical=n,legacy=n)
    elif case=="repeat":
        for _ in range(1000):
            for i in range(6):
                key(65)
            key(65,True)
        expected.update(physical=1000,legacy=1000,repeats=5000)
    elif case=="missing_up":
        # Two intended taps, with the first release already missing upstream.
        # No extended loss of callbacks, so indistinguishable from auto-repeat.
        for _ in range(500):
            key(65)
            tap(65)
        expected.update(physical=1000,legacy=500,repeats=500,received=500)
    elif case=="switch":
        for i in range(3):
            put(0,0x10001,i%2)
            for _ in range(50):
                tap(65+i)
        expected.update(physical=150,legacy=150,per_app=[100,50])
    elif case=="resume":
        # A is held as the session goes away. No release was received.
        for _ in range(50):
            tap(66)
        key(65)
        put(150,0x10000)
        tap(65,ms=300)
        for _ in range(50):
            tap(67,ms=300)
        expected.update(physical=102,legacy=102)
    elif case=="injected":
        for _ in range(1000):
            tap(65)
            tap(37,17)
        expected.update(physical=1000,legacy=2000,injected=1000)
    elif case=="dual_enter":
        for _ in range(500):
            key(13,False,0,scan=28)
            key(13,False,1,scan=28)
            key(13,True,1,scan=28)
            key(13,True,0,scan=28)
        expected.update(physical=1000,legacy=500)
    elif case=="shortcuts":
        # Both programs see the same input. One simulated Left after each chord.
        for _ in range(100):
            for prefix in (32,124):
                key(prefix)
                tap(74)
                key(prefix,True)
                tap(37,17)
            for vk in (125,126,8):
                tap(vk)
        expected.update(physical=700,legacy=900,injected=200)
    elif case=="buttons":
        for _ in range(100):
            for msg,button in ((513,0),(516,0),(519,0),(523,1),(523,2)):
                put(0,msg,0,0,button<<16)
                put(0,msg+1,0,0,button<<16)
            put(0,522,0,0,120<<16)
            put(0,526,0,0,(-60&65535)<<16)
            put(0,513,0,0,0,1)
            put(0,514,0,0,0,1)
        expected.update(clicks=500,legacy_clicks=600,wheel=150)
    elif case=="idle":
        for ms in range(100,DURATION_MS+1,100):
            put(ms,0)
    elif case in ("typing","populated"):
        for i in range(DURATION_MS//100):
            key(65+i%26,False,0,i*100)
            key(65+i%26,True,0,i*100+40)
        put(DURATION_MS,0)
        expected.update(physical=120,legacy=120)
        if case=="populated":
            expected.update(prior_apps=100,prior_keys=2600)
    elif case in ("motion","clock"):
        # Alternating 3-4-5 segments. A stationary sample lets the old 30 Hz
        # reporter publish the last partial interval without changing distance.
        for ms in range(DURATION_MS+1):
            put(ms,512 if case=="motion" else 0,100+3*(ms%2),100+4*(ms%2))
        put(DURATION_MS+80,512 if case=="motion" else 0,100,100)
        if case=="motion":
            expected.update(distance=60_000)
    else:
        raise ValueError(case)
    return events, expected


def verify(name,case,expected,data):
    rust = name=="rust"
    fields = {k.lower():v for k,v in data.items()}
    keys = fields["keypresses"]-200  # matched warm-up taps on Z
    counts = dict(fields["physicalkeycounts" if rust else "keypresscounts"])
    counts["Z"] -= 200
    if case=="populated":
        keys -= expected["prior_keys"]
        for i in range(26):
            counts[chr(65+i)] -= expected["prior_apps"]
        for i in range(expected["prior_apps"]):
            assert fields["appstats"][f"fixture{i:03d}"]["KeyPresses"] == 26
    counts = {k:v for k,v in counts.items() if v}
    clicks = [fields.get(b,0) for b in BUTTONS]
    distance, wheel = fields["mousedistance"],fields["scrolldistance"]
    actual = dict(keys=keys,clicks=sum(clicks),distance=distance,wheel=wheel)
    target = expected.get("received",expected["physical"]) if rust else expected["legacy"]
    assert keys == target == sum(counts.values()), (case,actual)
    assert sum(clicks) == expected["clicks" if rust else "legacy_clicks"], (case,actual)
    assert wheel==expected["wheel"] and distance==expected["distance"], (case,actual)
    if rust:
        assert fields["repeatkeydowns"] == expected["repeats"]
        assert fields["injectedkeydowns"] == expected["injected"]
        assert sum(fields["hourlyclicks"]) == sum(clicks)
        actual.update(batches=fields["batches"],repeats=fields["repeatkeydowns"],
                      injected=fields["injectedkeydowns"])
    if case=="buttons":
        assert clicks==[100 if rust else 200,100,100,100,100]
    if case=="dual_enter":
        assert counts==({"Enter":500,"NumEnter":500} if rust else {"Enter":500})
    if case=="injected":
        assert counts==({"A":1000} if rust else {"A":1000,"Left":1000})
    if case=="repeat":
        assert counts=={"A":1000}
    if case=="resume":
        assert counts=={"A":2,"B":50,"C":50}
    if case=="switch":
        buckets = {}
        for app,v in fields["appstats"].items():
            categories = {k:n for k,n in v["KeyPressCounts"].items() if k!="Z" and n}
            if categories:
                buckets[app.casefold().removesuffix(".exe")] = categories
        assert buckets=={"testpanelone":{"A":50,"C":50},"testpaneltwo":{"B":50}}, "app attribution"
        actual["per_app"]=[sum(buckets[k].values()) for k in sorted(buckets)]
        assert actual["per_app"]==expected["per_app"]
    if case in ("ordinary","burst","typing","populated"):
        n = expected["physical"]
        assert counts == {chr(65+i):n//26+int(i<n%26) for i in range(26)}
    if case=="shortcuts" and rust:
        assert counts["Space"]==counts["F13"]==100 and counts["J"]==200
        labels = ("BackspaceUpper","BackspaceLeft","BackspaceRightB")
        assert all(counts[key]==100 for key in labels)
        assert fields["bindings"]==[(5,1,"J",100),(5,2,"J",100)]
        actual["shortcuts"]=sum(row[3] for row in fields["bindings"])
    return actual
