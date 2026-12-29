"""Illustrate periodic and demand-driven work with the same synthetic activity."""

import json
from pathlib import Path


METRICS = {
    "TotalMs": "三个程序",
    "SpaceTome": "本体",
    "SpaceData": "数据服务",
    "SpaceMonitor": "机况",
    "BackgroundMs": "机况背景",
    "MainMs": "机况读数",
    "SamplerMs": "机况采样",
    "Cursor": "指针通知数",
    "InputMs": "输入线程",
    "ButtonProbes": "按钮测量请求",
    "Scans": "枚举窗口",
    "FrameSubmissions": "读数画面提交",
}
TRACE = "backgroundKCyclesPer2s"


def history():
    data = json.loads(Path(__file__).with_name("example.json").read_text("utf-8"))
    if data.get("kind") != "synthetic":
        raise ValueError("图解只使用合成数据")
    samples = [data["before"], data["after"]]
    for series in samples:
        if set(series) != set(METRICS) | {TRACE}:
            raise ValueError("示例的指标与图例不一致")
        for key, values in series.items():
            expected = 300 if key == TRACE else 10
            if len(values) != expected or not all(type(v) in (int, float) and v >= 0 for v in values):
                raise ValueError(f"{key} 应有 {expected} 个非负数")
    return periodic(*(series[TRACE] for series in samples)) + measured(samples)


def periodic(a, b):
    # One additional scan in every 15 two-second intervals.
    peaks = sorted(range(len(a)), key=a.__getitem__, reverse=True)[:20]
    if sorted(peaks) != list(range(1, 300, 15)) or min(a[i] for i in peaks) <= max(b) or max(a+b) >= 50000:
        raise ValueError("示例与尖峰标注或图表量程不符")

    def plot(values,title,color,label):
        marks=''.join(f'M{2*i+1} 100V{100-v/500:.3f}' for i,v in enumerate(values))
        grid=''.join(f'<span style="top:{y}%">{v}</span>' for y,v in [(10,'4500'),(40,'3000'),(70,'1500'),(100,'0')])
        axis=''.join(f'<span>{i}</span>' for i in range(0,11,2))
        return f'''<div class="trace-view">
        <div class="trace-legend"><b style="color:{color}">{title}</b><span>{label}</span></div>
        <div class="trace-box">{grid}
        <svg viewBox="0 0 600 100" preserveAspectRatio="none" role="img" aria-label="{title}，{label}">
         <path fill="none" stroke="#d1dfd9" stroke-width="1" vector-effect="non-scaling-stroke" d="M0 10H600 M0 40H600 M0 70H600 M0 99.5H600"/>
         <path fill="none" stroke="{color}" stroke-width="1.65" d="{marks}" class="trace-bars"/>
        </svg></div>
        <div class="trace-x" aria-hidden="true">{axis}</div></div>'''
    return f'''<details class="trace">
       <summary>合成示例 · 每 30 秒多做一次检查会怎样？</summary>
       <p>两组使用相同的虚构工作量。第一组每隔 30 秒多做一次检查，第二组只响应变化。每根线代表背景线程在两秒内消耗的 CPU 周期。横轴为分钟，纵轴以万为单位。</p>
       {plot(a,'定时','#a37035','每 30 秒出现一次尖峰，共 20 次')}
       {plot(b,'按需','#147363',f'最高约 {max(b)/10:,.1f} 万，低于定时检查时的尖峰')}
       <p><b>读图提示</b>　从第 4 秒开始，第一组每隔 30 秒出现一次尖峰，第二组去掉了这项工作。两组的其他活动保持一致。只看每分钟的总量，会很难辨认这个周期。</p>
       <p>这是说明读图方法的合成数据。实际 CPU 主频会变化，周期数不能直接换算成固定的秒数。</p>
     </details>'''


def measured(samples):
    options=''.join(f'<button type="button" data-usage="{i}" aria-pressed="{str(i==0).lower()}">{v}</button>' for i,(k,v) in enumerate(METRICS.items()))
    charts=''
    for i,(key,label) in enumerate(METRICS.items()):
        counted=key in ('Cursor','ButtonProbes','Scans','FrameSubmissions')
        divisor=1 if counted else 1000
        values=[[value / divisor for value in series[key]] for series in samples]
        def fmt(value):
            return f'{value:,.0f}' if counted else f'{value:.3f}'
        limit=max(max(part) for part in values) or 1
        marks=''
        for j in range(10):
            rows=''.join(f'<div class="usage-line v{k*2}"><span>{name}</span><i aria-hidden="true"><i style="width:{100*values[k][j]/limit:.3f}%"></i></i><b>{fmt(values[k][j])}</b></div>' for k,name in enumerate(['定时','按需']))
            marks+=f'<li><div class="usage-label">第 {j+1} 分钟</div><div>{rows}</div></li>'
        a,b=[sum(v) for v in values]
        unit,what=('次','累计次数') if counted else ('秒','累计 CPU 时间')
        hidden=' hidden' if i else ''
        charts+=f'<div class="usage-view" data-metric="{i}"{hidden}><p><b>{label} · 十分钟{what}</b>　定时 {fmt(a)} {unit}，按需 {fmt(b)} {unit}</p><ul>{marks}</ul></div>'
    return f'''<details class="usage supplement">
      <summary>合成示例 · 逐分钟查看 CPU 用时、窗口枚举和画面提交</summary>
      <p>两组均用相同的十分钟合成样本。每次额外检查假设用去 10 毫秒，背景线程的用时已计入机况，输入线程的用时已计入本体。</p>
      <div class="options" role="group" aria-label="查看各程序、内部线程用时或事件次数">{options}</div>
      <div aria-live="polite">{charts}</div>
      <p>同一张图内的条形长度可以直接比较，切换指标时刻度随之调整。这里仅演示额外检查的影响，数值不代表实际性能。</p>
      <p><b>试试看</b>　切换到「机况背景」看两组的时间差，再看「指针通知数」和「读数画面提交」。这两项计数应该相同。</p>
    </details>'''
