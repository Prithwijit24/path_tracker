import datetime as dt

import pytest

from path_tracker.db import Database
from path_tracker.repository import Repository, range_bounds

DAY = dt.date(2026, 12, 9)


@pytest.fixture()
def repo(tmp_path):
    db = Database(tmp_path / "test.duckdb")
    yield Repository(db)
    db.close()


def make_tree(repo, category="technical"):
    topic = repo.create_topic(category, "Python", "backend")
    sub = repo.create_subtopic(topic, "DuckDB basics")
    return topic, sub


def test_topic_crud_and_validation(repo):
    topic = repo.create_topic("theoretical", " OS ")
    assert repo.get_topic(topic)["title"] == "OS"  # stripped
    repo.update_topic(topic, "Operating Systems", "kernels")
    row = repo.get_topic(topic)
    assert row["title"] == "Operating Systems" and row["category"] == "theoretical"
    with pytest.raises(ValueError):
        repo.create_topic("technical", "   ")
    with pytest.raises(ValueError):
        repo.create_topic("bogus-category", "X")
    assert [t["id"] for t in repo.list_topics("theoretical")] == [topic]
    assert repo.list_topics("soft_skills") == []


def test_task_crud_complete_toggle_and_update(repo):
    _, sub = make_tree(repo)
    task = repo.create_task(sub, "Read docs", DAY)
    rows = repo.list_tasks(sub)
    assert rows[0]["status"] == "pending" and rows[0]["completed_at"] is None

    repo.set_task_completed(task, True, when=dt.datetime(2026, 12, 9, 18, 30))
    row = repo.list_tasks(sub)[0]
    assert row["status"] == "completed"
    assert row["completed_at"] == dt.datetime(2026, 12, 9, 18, 30)

    repo.set_task_completed(task, False)
    assert repo.list_tasks(sub)[0]["completed_at"] is None

    repo.update_task(task, "Read DuckDB docs", DAY + dt.timedelta(days=1), "notes")
    row = repo.list_tasks(sub)[0]
    assert row["title"] == "Read DuckDB docs"
    assert row["task_date"] == DAY + dt.timedelta(days=1)

    repo.delete_task(task)
    assert repo.list_tasks(sub) == []


def test_manual_cascade_deletes(repo):
    topic, sub = make_tree(repo)
    repo.create_task(sub, "t1", DAY)
    assert repo.topic_child_counts(topic) == {"subtopics": 1, "tasks": 1}
    repo.delete_topic(topic)
    assert repo.get_topic(topic) is None
    assert repo.list_subtopics(topic) == []

    topic2, sub2 = make_tree(repo)
    repo.create_task(sub2, "t2", DAY)
    repo.delete_subtopic(sub2)
    assert repo.list_tasks(sub2) == []
    assert repo.get_topic(topic2) is not None  # parent survives subtopic delete


def test_usage_upsert_and_sessions(repo):
    repo.add_usage(DAY, 60)
    repo.add_usage(DAY, 30)
    assert repo.get_usage(DAY) == 90
    assert repo.get_usage(DAY + dt.timedelta(days=1)) == 0
    with pytest.raises(ValueError):
        repo.add_usage(DAY, -1)

    sid = repo.start_session(dt.datetime(2026, 12, 9, 9, 0))
    repo.heartbeat_session(sid, 120)
    # simulate crash: session left open -> recovered (closed), seconds kept
    assert repo.recover_orphan_sessions() == 1
    assert repo.recover_orphan_sessions() == 0


def test_range_bounds():
    assert range_bounds("daily", today=DAY) == (DAY, DAY)
    s, e = range_bounds("weekly", today=DAY)
    assert (e - s).days == 6 and e == DAY
    s, e = range_bounds("monthly", today=DAY)
    assert (s, e) == (dt.date(2026, 12, 1), dt.date(2026, 12, 31))
    s, e = range_bounds("yearly", today=DAY)
    assert (s.year, e.year) == (2026, 2026)
    with pytest.raises(ValueError):
        range_bounds("custom", start=DAY, end=DAY - dt.timedelta(days=1), today=DAY)


def test_dashboard_stats(repo):
    topic, sub = make_tree(repo)
    repo.add_usage(DAY, 3600)
    repo.add_usage(DAY - dt.timedelta(days=1), 1800)
    t_done = repo.create_task(sub, "done today", DAY)
    repo.set_task_completed(t_done, True, when=dt.datetime(2026, 12, 9, 12, 0))
    t_yday = repo.create_task(sub, "done yesterday", DAY - dt.timedelta(days=1))
    repo.set_task_completed(t_yday, True, when=dt.datetime(2026, 12, 8, 12, 0))
    repo.create_task(sub, "overdue", DAY - dt.timedelta(days=2))

    stats = repo.dashboard_stats(DAY - dt.timedelta(days=2), DAY, today=DAY)
    assert stats["kpis"]["total_seconds"] == 5400
    assert stats["kpis"]["tasks_scheduled"] == 3
    assert stats["kpis"]["completions_in_range"] == 2
    assert stats["kpis"]["streak_days"] == 2
    assert [p["title"] for p in stats["overdue_tasks"]] == ["overdue"]
    assert stats["overdue_tasks"][0]["category"] == "technical"

    series = stats["time_series"]
    assert len(series) == 3  # every day filled, no gaps
    assert series[-1]["seconds"] == 3600 and series[-1]["completed"] == 1
    cat = [c for c in stats["category_stats"] if c["category"] == "technical"][0]
    assert cat["scheduled"] == 3 and cat["completed_scheduled"] == 2
    assert cat["completions"] == 2
