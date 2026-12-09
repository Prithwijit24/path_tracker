import datetime as dt

from path_tracker.clock import UsageTracker

T0 = dt.datetime(2026, 12, 9, 23, 59, 30)


def test_ticks_accumulate_and_flush():
    flushed = {}
    tr = UsageTracker(on_flush=lambda d, s: flushed.__setitem__(d, flushed.get(d, 0) + s),
                      start=T0, today_seconds=100)
    assert tr.advance(T0 + dt.timedelta(seconds=10)) == 10
    assert tr.display_seconds() == 110
    tr.flush()
    assert flushed == {dt.date(2026, 12, 9): 10}
    tr.flush()  # second flush is a no-op
    assert flushed == {dt.date(2026, 12, 9): 10}


def test_midnight_split():
    flushed = {}
    tr = UsageTracker(on_flush=lambda d, s: flushed.__setitem__(d, s), start=T0)
    tr.advance(T0 + dt.timedelta(seconds=90))  # 30s today + 60s tomorrow
    tr.flush()
    assert flushed == {dt.date(2026, 12, 9): 30, dt.date(2026, 12, 10): 60}
    assert tr.display_seconds() == 60  # new day starts from 0 + elapsed


def test_pause_and_backwards_clock():
    tr = UsageTracker(start=T0)
    tr.advance(T0 + dt.timedelta(seconds=5))
    tr.pause()
    assert tr.advance(T0 + dt.timedelta(seconds=3600)) == 0
    tr.resume(T0 + dt.timedelta(seconds=3600))
    assert tr.advance(T0 + dt.timedelta(seconds=3605)) == 5
    # system clock jumps backwards: clamped, never negative
    assert tr.advance(T0) == 0
    assert tr.display_seconds() >= 0
