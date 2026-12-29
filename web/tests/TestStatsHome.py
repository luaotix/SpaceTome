"""Check the live shell and the complete read-only page for browsers without scripts."""
import os
import argparse
from datetime import date
from html.parser import HTMLParser
import re
from urllib.request import ProxyHandler, build_opener


class Homepage(HTMLParser):
    def __init__(self):
        super().__init__()
        self.fields = {}
        self.text = {}
        self.current = None
        self.slots = set()
        self.heatmap_depth = 0
        self.trends = 0

    def handle_starttag(self, tag, attributes):
        attrs = dict(attributes)
        self.current = attrs.get("id")
        if self.current:
            self.fields[self.current] = attrs
        if tag == "div" and (self.heatmap_depth or self.current == "ov-heatmap"):
            self.heatmap_depth += 1
        if self.heatmap_depth and tag == "button" and "kb-key" in attrs.get("class", "").split():
            self.slots.add(attrs["data-key-slot"])
        if tag == "svg" and "ov-trend-preview" in attrs.get("class", "").split():
            self.trends += 1

    def handle_data(self, data):
        if self.current and data.strip():
            self.text[self.current] = data.strip()

    def handle_endtag(self, tag):
        if tag == 'div' and self.heatmap_depth:
            self.heatmap_depth -= 1
        self.current = None


def verify(port):
    opener = build_opener(ProxyHandler({}))
    with opener.open(f"http://127.0.0.1:{port}/", timeout=8) as response:
        shell = response.read().decode("utf-8")
    assert "data-live-sources" in shell and "0; url=/saved" in shell
    initial = Homepage()
    initial.feed(shell)
    assert initial.text.get("ov-keys") == "—" and not initial.slots, "在线首页提前显示了上次的键鼠记录"
    with opener.open(f"http://127.0.0.1:{port}/saved", timeout=8) as response:
        page = Homepage()
        page.feed(response.read().decode("utf-8"))
    assert "hidden" not in page.fields["forest-score"], "评分卡仍是隐藏状态"
    score = page.text["fs-score-value"]
    if score == "—":
        assert page.text["fs-score-status"], "缺少未评分原因"
    else:
        assert score == page.text["header-score-value"], "顶栏和卡片分数不一致"
    assert re.fullmatch(r"\d{2}:\d{2}:\d{2}", page.text["header-clock-time"])
    sync = page.text["header-sync-value"]
    assert sync == "暂无" or re.search(r"\d{2}:\d{2}$", sync), "缺少同步时间"
    day = date.fromisoformat(page.fields["ov-date"]["value"])
    assert page.text["ov-date-label"] == f"{day.year}年{day.month}月{day.day}日"
    assert page.slots == {str(slot) for slot in range(108)} and page.text["ov-heatmap-caption"], "缺少默认配列键帽或热度说明"
    assert page.trends == 3 and all(page.text["ov-" + k + "-period"] for k in ("keys", "chars", "combos"))
    assert page.text["ov-writing-note"], "写作卡片缺少记录状态"
    print(f"首页 HTML 通过，{day}，综合指数 {score}，同步 {sync}，{len(page.slots)} 个配列键帽，三张趋势图。")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("port", type=int, help="由 Chrome 测试提供的隔离服务端口")
    verify(parser.parse_args().port)
