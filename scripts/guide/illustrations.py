"""Interactive supplements to the Markdown reader. All actions are local simulations."""

from html import escape
from typing import NamedTuple


def svg(path):
    return '<svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7" aria-hidden="true">'+path+'</svg>'

PATHS = {
 'host':'<rect x="2" y="5" width="20" height="14" rx="3"/><path d="M6 9h.01M10 9h.01M14 9h.01M18 9h.01M6 12h.01M10 12h.01M14 12h.01M18 12h.01M8 15h8"/>',
 'db':'<ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v14a8 3 0 0 0 16 0V5M4 12a8 3 0 0 0 16 0"/>',
 'monitor':'<rect x="2" y="3" width="20" height="15" rx="2"/><path d="M8 21h8m-4 0v-3M5 11h3l2-4 3 7 2-4h4"/>',
 'notes':'<path d="M5 3h14v12l-6 6H5zM13 21v-6h6M8 7h8M8 11h5"/>',
 'layout':'<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M11 3v18M11 13h10"/>',
 'web':'<rect x="2" y="4" width="20" height="16" rx="2"/><path d="M2 9h20M6 6.5h.01M9 6.5h.01M7 17v-3M12 17v-5M17 17v-2"/>',
 'print':'<path d="M6 8V3h12v5M6 17H3V8h18v9h-3m-12-3h12v7H6zM17 11h1"/>',
 'top':'<path d="M6 12l6-6 6 6M12 6v14"/>',
 'search':'<circle cx="10" cy="10" r="6.5"/><path d="M15 15l6 6"/>',
 'menu':'<path d="M4 6h16M4 12h16M4 18h16"/>',
 'right':'<path d="M3 12h17m-6-6 6 6-6 6"/>',
 'pin':'<circle cx="12" cy="12" r="9"/><path d="M12 8v4l3 2"/>'
}


def icon(name):
    return svg(PATHS[name])


class Program(NamedTuple):
    name: str
    process: str
    task: str
    icon: str
    description: str
    example: tuple[str, str, str]


RESIDENT = (
    Program("本体", "SpaceTome", "接收按键，调度工具", "host",
            "本体是唯一的托盘入口。按键发生时，它能直接执行动作，也能把统计分批交给数据服务。打开机况设置时，它会直接找机况。",
            ('按下快捷键', '本体识别动作', '唤起对应工具')),
    Program("数据服务", "SpaceData", "统计入账，提供查询", "db",
            "数据服务启动机况，接收键鼠与机况的汇总。启动机况和保存记录都不用等本机网页连通。",
            ('键迹交付批次', '数据服务写入主库', '本体收到确认')),
    Program("机况", "SpaceMonitor", "采样并显示在任务栏", "monitor",
            "机况将硬件和流量统计交给数据服务。点击读数时，它会直接通知本体打开应用网络或设置窗口。背景和数字各有工作规则。",
            ('点击任务栏读数', '机况通知本体', '打开应用网络')),
)

ON_DEMAND = (
    Program("便笺与文匣", "SpaceNotes", "编辑和保存文字", "notes",
            "本体可以启动对应窗口，也可以给已有窗口发消息。便笺正文和文匣短语由 SpaceNotes 分开管理，文匣还把标签索引留给主面板搜索。",
            ('文匣保存标签', '更新标签索引', '主面板搜索标签')),
    Program("窗序", "SpaceLayout", "管理窗口方案", "layout",
            "窗序用来编辑、记录和恢复方案。开启自动归位后，即使方案窗口关了，本体仍会在新窗口出现时核对规则。",
            ('窗序保存方案', '本体接收新窗口通知', '按方案归位')),
    Program("迹录", "浏览器 · Jilu", "查看与录入数据", "web",
            "本体优先唤回原标签页。网页暂时连不上时，键鼠仍能交付统计，机况仍能采样。若端口改变，按空格＋F6 重新打开。",
            ('按空格＋F6', '唤回或打开迹录', '读取已保存的统计')),
)


def program_card(item):
    selected = str(item is RESIDENT[0]).lower()
    route = escape("|".join(item.example))
    return (
        f'<button type="button" class="node" aria-controls="node-note" aria-pressed="{selected}" '
        f'data-kind="{item.icon}" data-fact="{escape(item.description)}" data-route="{route}">'
        f'<span class="badge">{icon(item.icon)}</span><span class="nodewords">'
        f'<b>{escape(item.name)}</b><small>{escape(item.process)}</small></span>'
        f'<span class="task">{escape(item.task)}</span></button>'
    )


def diagram(tree):
    first = RESIDENT[0]
    arrow = icon("right")
    parts = [
        '<div class="map supplement"><div class="mapbar">'
        '<b>启动关系</b><span>点选程序看它与谁配合</span></div>'
    ]
    for label, group in [("日用常驻", RESIDENT), ("按需打开", ON_DEMAND)]:
        separator = (f'<span class="arr"><span>启动</span>{arrow}</span>'
                     if group is RESIDENT else '<i class="gap"></i>')
        cards = separator.join(program_card(item) for item in group)
        parts.append(f'<div class="lane"><div class="lane-name">{label}</div>'
                     f'<div class="nodes">{cards}</div></div>')
    steps = arrow.join(f'<span>{escape(step)}</span>' for step in first.example)
    parts.append(
        f'<div class="node-note" id="node-note" aria-live="polite"><b>{escape(first.name)}</b>'
        f'<span>{escape(first.description)}</span></div>'
        f'<div class="route" aria-live="polite">{steps}</div></div>'
        f'<pre class="base-tree">{escape(tree)}</pre>'
    )
    return "\n".join(parts)


def scene():
    labels=['普通窗口','音乐预览','真正全屏','回到桌面']
    captions=['普通窗口前台','按下预览里的暂停键','应用覆盖整个屏幕','所有应用最小化']
    notes=['普通和最大化都用系统原样。恢复后停止续期，不再查 TranslucentTB。约 10 秒核对连接和窗口，数字照常更新。','小卡片获得焦点，背景和读数都保留。切歌时短暂失去裁剪也继续绘制，预览期间约 600 毫秒检查它是否已关闭。','读数让出整个屏幕，采样仍然继续。退出全屏后再检查显示位置。','应用全透明前先看 TranslucentTB 是否占用。效果生效后约 600 毫秒续期，续期本身不查冲突。失联后能自动还原。']
    body=''.join(f'<button type="button" data-scene="{i}" data-note="{notes[i]}" data-title="{captions[i]}" aria-pressed="{str(i==1).lower()}">{n}</button>' for i,n in enumerate(labels))
    return f'''<div class="demo scene supplement" data-current="1">
      <div class="mapbar"><b>切换场景看结果</b><span>示意图 · 只给桌面设全透明</span></div>
      <div class="options" role="group" aria-label="场景示例">{body}</div>
      <div class="scene-body">
        <div class="desk" aria-hidden="true">
          <div class="win"><i></i><i></i><i></i><div></div><div></div><div></div></div>
          <div class="strip"><i>S</i><i>♫</i><i>✧</i><div class="digits">↑ 12<br>↓ 86<br>核 8%<br>存 41%<br>字 130<br>键 320</div></div>
          <div class="pop"><small>音乐预览</small><div>♫</div><span>◀　Ⅱ　▶</span></div>
          <div class="full">全屏应用</div>
        </div>
        <div class="scopy" aria-live="polite"><b>{captions[1]}</b><p>{notes[1]}</p><small>图中数据仅作示意，切换不会改变系统。</small></div>
      </div>
    </div>'''


def keydemo():
    return '''<div class="demo keydemo supplement">
    <div class="mapbar"><b>模拟键控和键迹的开关</b><span>仅供演示，不会改变设置</span></div>
    <div class="keygrid"><div class="options" role="group" aria-label="模拟两个功能的开关">
    <button type="button" aria-pressed="true" id="act">键控 <span>开</span></button>
    <button type="button" aria-pressed="true" id="rec">键迹 <span>开</span></button>
    </div><div id="keyout" aria-live="polite"><b>共用的键鼠监听在运行</b><span>组合动作和键鼠统计都在工作，监听每 750 毫秒自检。</span></div></div></div>'''


SHORT_INTERVALS = {
  "统计写入检查":"仅在启动后尚未确认写入时重试。首次重试等约 300 毫秒，确认后就停。",
  "本体自检":"持续检查，键控或键迹至少开启一项时生效。用来发现监听失效。",
  "清风打字数":"保存后短暂等待，合并一轮写入和改名。没有写入就不启动这次等待。",
  "网速、CPU、内存":"只有选了最快的 0.5 秒采样档才会持续每秒两次。",
  "各应用流量":"需开启应用流量并选最快档。这里涉及查看进程列表，工作量相对大。",
  "背景场景":"窗口变化后等动画结束。普通和最大化外观相同时，无需单独每 2 秒唤醒。",
  "外观维护":"只在改色时续期。查运行标记无需遍历进程，也不单独设定时器。",
  "Explorer 内的组件":"改了背景或申请了间距才持续检查。两项互相独立，各自在还原后停止。",
  "文字位置和层级":"只接收任务栏线程的位置通知，避免前台应用里的鼠标移动反复打断读数线程。",
  "按钮和让位":"调整位置时短暂复测，持续占用间距时才续期。续期不必重新测量。",
  "自动字色与轮显":"底色改变时确认一次，减少明暗闪动。连续取样失败会放慢。",
  "主面板":"展开概览需要新传感器时，只有首次回复最多等约 600 毫秒。硬件先返回就先显示。",
  "机况设置与应用网络":"只在应用网络弹窗打开、跟随采样且选了最快档时可能达到每秒两次。",
  "混音面板":"打开才持续测量，保证音量条跟得上声音。收起即停止。",
  "自动归位":"新窗口出现后短暂检查，等应用自己完成定位。没有待处理窗口就停止。",
  "便笺与取色":"停笔后延迟写一次草稿，继续输入会重算时间。"
}


def toolbar(total):
    options = ["全部", "后台定时与批量", "界面与操作", "只看机况", "少于 1 秒"]
    buttons = "".join(
        f'<button type="button" aria-pressed="{str(i == 0).lower()}" data-filter="{i}">{text}</button>'
        for i, text in enumerate(options)
    )
    return (
        f'<div class="filters supplement"><div class="options" role="group" aria-label="按工作范围筛选">{buttons}</div>'
        f'<div class="findbar"><label>{icon("search")}<input type="search" id="query" autocomplete="off" '
        f'placeholder="查找功能或动作" aria-label="查找功能或动作"></label>'
        f'<span aria-live="polite" id="tcount">共 {total} 项</span></div></div>'
        '<p class="supplement" hidden id="shortNote">每项至少有一个间隔短于一秒。其中包含操作后的一次性等待。每行先说明何时会运行。</p>'
        '<p hidden id="empty">没有匹配的工作。可以缩短关键词，或切换到「全部」。</p>'
    )


def sensordemo():
    return '''<div class="demo sensor-demo supplement">
    <div class="mapbar"><b>模拟显卡的四种用途</b><span>只演示需求，不读取硬件或修改设置</span></div>
    <div class="keygrid"><div class="options" role="group" aria-label="模拟显卡用途">
    <button type="button" aria-pressed="true" id="history-gpu">保留显卡历史 <span>开</span></button>
    <button type="button" aria-pressed="false" id="show-gpu">任务栏显示占用 <span>关</span></button>
    <button type="button" aria-pressed="true" id="alert-gpu">温度提醒 <span>开</span></button>
    <button type="button" aria-pressed="false" id="overview-gpu">展开概览 <span>关</span></button>
    </div></div>
    <div id="sensorout" aria-live="polite"><b>读取显卡占用和温度</b><span>有效读数计入今后的显卡历史。</span></div>
    <small>按开关生效后的稳定状态演示。收起概览后，最后一次临时请求约 6 秒到期。</small>
    </div>'''
