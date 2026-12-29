"""Build the offline SpaceTome reader from the repository's Markdown source."""

import argparse
import base64
import os
import re
from datetime import date
from html import escape
from pathlib import Path
from string import Template
from urllib.parse import quote

import charts
import illustrations as ui


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SOURCE = ROOT / "docs/how-spacetome-works.md"
DEFAULT = ROOT / ".artifacts/guide/SpaceTome-工作原理.html"

# Short navigation labels and stable fragment IDs. The Markdown determines order.
CHAPTERS = {
    "开机以后，谁在工作": ("start", "常驻的三个程序"),
    "从功能找到负责的程序": ("features", "功能与入口"),
    "一次操作怎样传到下一个模块": ("flow", "操作怎样传递"),
    "任务栏为什么要分开处理": ("bar", "任务栏与音乐预览"),
    "不碰电脑的一分钟": ("idle", "空闲的一分钟"),
    "哪些工作还会定时进行": ("timers", "后台工作清单"),
    "关掉一项功能，哪些工作会停": ("switches", "关闭与暂停"),
    "资料保存在哪里": ("storage", "资料与隐私"),
    "这些程序靠什么配合": ("tech", "技术和查证入口"),
}
TIMER_GROUPS = {
    "本体和数据服务": "host",
    "机况采样与保存": "sampling",
    "任务栏与机况通信": "taskbar",
    "打开界面或发生操作以后": "visible",
}
TAGS = ["事件", "合并", "定时", "批量", "混合", "采样", "心跳", "界面"]
TOKENS = re.compile(r"`([^`]+)`|\*\*(.+?)\*\*|\[([^]]+)\]\(([^)]+)\)")


class Reader:
    """Render the small Markdown subset used in this guide, with local links."""

    def __init__(self, directory):
        self.directory = directory
        self.timers = set()

    def href(self, target):
        path = target.resolve(strict=True)
        if not path.is_file() or not path.is_relative_to(ROOT):
            raise ValueError(f"读本链接须指向仓库内的文件 {target}")
        relative = Path(os.path.relpath(path, self.directory)).as_posix()
        return quote(relative)

    def inline(self, text):
        parts = []
        start = 0
        for token in TOKENS.finditer(text):
            parts.append(escape(text[start:token.start()]))
            code, bold, label, link = token.groups()
            if code:
                parts.append(f"<code>{escape(code)}</code>")
            elif bold:
                parts.append(f"<strong>{escape(bold)}</strong>")
            else:
                document, separator, fragment = link.partition("#")
                url = self.href(SOURCE.parent / document)
                if separator:
                    url += "#" + quote(fragment)
                parts.append(f'<a href="{url}" target="_blank" rel="noopener">{escape(label)}</a>')
            start = token.end()
        parts.append(escape(text[start:]))
        return "".join(parts)

    def timer_attributes(self, group, name, trigger):
        if name in self.timers:
            raise ValueError(f"工作清单有重名项目 {name}")
        self.timers.add(name)
        background = group != "visible" and trigger not in ("事件", "合并")
        if name == "今日综合指数":
            background = True
        tip = escape(ui.SHORT_INTERVALS.get(name, ""))
        return f' data-bg="{int(background)}" data-group="{group}" data-short="{tip}"'

    def table(self, chapter, subheading, number, block):
        head, separator, *rows = [
            [cell.strip() for cell in line.strip("|").split("|")] for line in block.splitlines()
        ]
        if not rows or separator != ["---"] * len(head) or any(len(row) != len(head) for row in rows):
            raise ValueError(f"请检查表格分隔线和列数 {head}")
        parts = [f'<div class="tbl t{number}"><table><thead><tr>']
        parts.extend(f'<th scope="col">{escape(label)}</th>' for label in head)
        parts.append("</tr></thead><tbody>")
        minute = chapter == "idle" and head[0] == "一分钟内做的事"
        if minute:
            counts = [int(re.search(r"\d+", row[1])[0]) for row in rows]
            peak = max(counts) or 1
        for i, row in enumerate(rows):
            name = row[0]
            attrs = ""
            if chapter == "timers":
                attrs = self.timer_attributes(TIMER_GROUPS[subheading], name, row[1])
            parts.append(f"<tr{attrs}>")
            for column, value in enumerate(row):
                cell = self.inline(value)
                if chapter == "features" and column == 0 and " · " in name:
                    label, key = name.split(" · ", 1)
                    cell = f'<strong>{escape(label)}</strong><span class="keycap">{escape(key)}</span>'
                if chapter == "timers":
                    if column == 1:
                        cell = f'<span class="tag tag{TAGS.index(value)}">{cell}</span>'
                    if column == 2 and name in ui.SHORT_INTERVALS:
                        tip = escape(ui.SHORT_INTERVALS[name])
                        cell = f'<strong class="cadence supplement">{tip}</strong>{cell}'
                if minute and column == 1:
                    width = 100 * counts[i] / peak
                    cell = (f'<span class="quant">{cell}</span>'
                            f'<i class="bar"><i style="width:{width:.3f}%"></i></i>')
                tag = "td" if column else "th"
                scope = "" if column else ' scope="row"'
                parts.append(f'<{tag}{scope} data-label="{escape(head[column])}">{cell}</{tag}>')
            parts.append("</tr>")
        parts.append("</tbody></table></div>")
        return "".join(parts)

    def section(self, chapter, body):
        parts = []
        heading = ""
        tables = 0
        for block in re.split(r"\n{2,}", body.strip()):
            if block.startswith("```text\n"):
                if chapter != "start" or not block.endswith("\n```"):
                    raise ValueError("请检查启动关系图")
                parts.append(ui.diagram(block.split("\n", 1)[1].rsplit("\n", 1)[0]))
            elif block.startswith("### "):
                heading = block[4:]
                parts.append(f"<h3>{self.inline(heading)}</h3>")
            elif block.startswith("| "):
                parts.append(self.table(chapter, heading, tables, block))
                tables += 1
            elif block.startswith("> "):
                parts.append(f"<blockquote>{self.inline(block[2:])}</blockquote>")
            elif block.startswith(("1. ", "- ")):
                tag = "ol" if block.startswith("1. ") else "ul"
                items = [re.sub(r"^(?:\d+\. |- )", "", line) for line in block.splitlines()]
                entries = "".join(f"<li>{self.inline(item)}</li>" for item in items)
                parts.append(f"<{tag}>{entries}</{tag}>")
            else:
                cls = ' class="endnote"' if block.startswith("本文依据") else ""
                parts.append(f"<p{cls}>{self.inline(block)}</p>")
        if chapter == "bar":
            parts.insert(1, ui.scene())
        elif chapter == "timers":
            missing = ui.SHORT_INTERVALS.keys() - self.timers
            if missing:
                raise ValueError(f"短间隔提示找不到对应项目 {missing}")
            parts.insert(1, ui.toolbar(len(self.timers)))
        elif chapter == "switches":
            parts.insert(1, ui.keydemo() + ui.sensordemo())
        elif chapter == "idle":
            parts.append(charts.history())
        return "\n".join(parts)

    def render(self):
        preface, *sections = SOURCE.read_text("utf-8-sig").strip().split("\n## ")
        title, metadata, lead = preface.strip().split("\n\n")
        title = escape(title.removeprefix("# "))
        brand, edition, when = metadata.split(" · ")
        when = when.removesuffix("核对")
        day = date(*map(int, re.findall(r"\d+", when)))
        chapters = [section.split("\n", 1) for section in sections]
        if len(chapters) != len(CHAPTERS) or {h for h, _ in chapters} != set(CHAPTERS):
            raise ValueError("请核对原稿二级标题和 CHAPTERS 目录")
        nav = []
        content = []
        for index, (name, body) in enumerate(chapters, 1):
            chapter, short = CHAPTERS[name]
            badge = f"<span>{index:02d}</span>"
            nav.append(f'<a href="#{chapter}">{badge}{escape(short)}</a>')
            article = self.section(chapter, body)
            content.append(f'<section id="{chapter}"><h2>{badge}{escape(name)}</h2>{article}</section>')
        logo = (ROOT / "apps/space-tome/view/panel/SpaceTome-app.svg").read_text("utf-8-sig").strip()
        template = Template((HERE / "page.html").read_text("utf-8"))
        return template.substitute(
            title=title, heading=title.replace("SpaceTome", "<span>SpaceTome</span>", 1),
            brand=escape(brand), edition=escape(edition), iso_date=day.isoformat(), date=escape(when),
            lead=self.inline(lead), source_url=self.href(SOURCE), logo=logo,
            ico="data:image/svg+xml;base64," + base64.b64encode(logo.encode()).decode(),
            css=(HERE / "guide.css").read_text("utf-8"), js=(HERE / "guide.js").read_text("utf-8"),
            nav="\n".join(nav), chapters="\n".join(content),
            **{k + "_icon": ui.icon(k) for k in ("menu", "notes", "print", "right", "top")},
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=DEFAULT, help="输出 HTML 路径")
    parser.add_argument("--check", action="store_true", help="只比对已有 HTML，不写文件")
    args = parser.parse_args()
    target = args.output.resolve()
    if target.suffix.lower() != ".html" or target.is_relative_to(HERE):
        parser.error("输出应为生成工具目录以外的 HTML 文件")
    reader = Reader(target.parent)
    data = reader.render().encode("utf-8")
    if args.check:
        if not target.is_file() or target.read_bytes() != data:
            parser.error(f"图解缺失或需要重新生成 {target}")
    else:
        target.parent.mkdir(exist_ok=True, parents=True)
        target.write_bytes(data)
    print(f"{'Checked' if args.check else 'Built'} {target} ({len(CHAPTERS)} sections, {len(reader.timers)} tasks)")


if __name__ == "__main__":
    main()
